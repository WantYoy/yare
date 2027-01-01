use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{Mutex, mpsc};
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use yare_protocol::{
    AgentFrame, ClientFrame, E2eReceiver, E2eSender, NatType, P2pOffer, P2pSignal, PeerRole,
    RpcRequest, RpcResponse, STREAM_KIND_PTY, STREAM_KIND_RPC, agent_respond_handshake,
    bind_and_discover_candidates, build_quic_server_config, create_quic_endpoint, decode_frame,
    derive_punch_token, encode_frame, generate_ephemeral_quic_cert, punch_udp_hole,
    random_nonce_16, read_quic_frame, write_quic_frame,
};

use crate::fs_ops;
use crate::pty_ops::{self, LocalPty, LocalStdio};

pub fn build_ws_request(
    url: &str,
    token: &str,
) -> Result<tokio_tungstenite::tungstenite::http::Request<()>> {
    let mut req = url
        .into_client_request()
        .with_context(|| format!("invalid WebSocket URL `{url}`"))?;
    let auth_value = format!("Bearer {token}")
        .parse()
        .context("invalid characters in relay token")?;
    req.headers_mut().insert("Authorization", auth_value);
    Ok(req)
}

fn extract_ws_host(ws_url: &str) -> Option<String> {
    let rest = ws_url
        .strip_prefix("wss://")
        .or_else(|| ws_url.strip_prefix("ws://"))
        .or_else(|| ws_url.strip_prefix("https://"))
        .or_else(|| ws_url.strip_prefix("http://"))
        .unwrap_or(ws_url);
    let authority = rest.split('/').next()?;
    if authority.starts_with('[') {
        authority.split(']').next().map(|s| format!("{s}]"))
    } else {
        Some(authority.split(':').next()?.to_string())
    }
}

async fn resolve_relay_udp_addrs(ws_url: &str, udp_ports: &[u16]) -> (Vec<SocketAddr>, bool) {
    let host = extract_ws_host(ws_url).unwrap_or_default();
    let is_loopback = matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]");
    if host.is_empty() || udp_ports.is_empty() {
        return (Vec::new(), is_loopback);
    }
    let ip_opt = tokio::time::timeout(
        Duration::from_millis(300),
        tokio::net::lookup_host((host.as_str(), udp_ports[0])),
    )
    .await
    .ok()
    .and_then(|r| r.ok())
    .and_then(|mut it| it.find(|a| a.is_ipv4()))
    .map(|a| a.ip());

    let addrs = match ip_opt {
        Some(ip) => udp_ports.iter().map(|&p| SocketAddr::new(ip, p)).collect(),
        None => Vec::new(),
    };
    (addrs, is_loopback)
}

struct DirectQuicStreams {
    _endpoint: quinn::Endpoint,
    _conn: quinn::Connection,
    pty_tx: quinn::SendStream,
    pty_rx: quinn::RecvStream,
    rpc_tx: quinn::SendStream,
    rpc_rx: quinn::RecvStream,
}

async fn recv_e2e_ws_binary<S>(ws_rx: &mut S, e2e_rx: &mut E2eReceiver) -> Result<Vec<u8>>
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match ws_rx.next().await {
            Some(Ok(Message::Binary(ct))) => {
                return e2e_rx
                    .decrypt(&ct)
                    .map_err(|e| anyhow!("E2EE decrypt failed: {e}"));
            }
            Some(Ok(Message::Close(_))) | None => return Err(anyhow!("tunnel closed")),
            Some(Err(e)) => return Err(anyhow!("WS read error: {e}")),
            _ => {}
        }
    }
}

async fn send_e2e_ws_frame<S, T: serde::Serialize>(
    ws_tx: &mut S,
    e2e_tx: &mut E2eSender,
    value: &T,
) -> Result<()>
where
    S: SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    let plain = encode_frame(value)?;
    let ct = e2e_tx
        .encrypt(&plain)
        .map_err(|e| anyhow!("E2EE encrypt failed: {e}"))?;
    ws_tx.send(Message::Binary(ct.into())).await?;
    Ok(())
}

pub async fn handle_tunnel(
    relay_ws_base: String,
    token: String,
    session_id: String,
    udp_rendezvous_ports: Vec<u16>,
    default_root: String,
) -> Result<()> {
    let base = relay_ws_base.trim_end_matches('/');
    let url = format!("{base}/ws/tunnel?session={session_id}");
    let req = build_ws_request(&url, &token)?;
    let (ws_stream, _) = connect_async_with_config(req, None, true)
        .await
        .with_context(|| format!("failed to open tunnel WS to `{url}`"))?;
    let (mut ws_tx, mut ws_rx) = ws_stream.split();

    // 1. E2EE Handshake (ClientHello -> AgentHello)
    let client_hello = loop {
        match ws_rx.next().await {
            Some(Ok(Message::Binary(data))) => break data.to_vec(),
            Some(Ok(Message::Ping(p))) => {
                let _ = ws_tx.send(Message::Pong(p)).await;
            }
            Some(Ok(Message::Close(_))) | None => {
                return Err(anyhow!("tunnel closed before E2EE handshake"));
            }
            Some(Err(e)) => return Err(anyhow!("tunnel read error during handshake: {e}")),
            _ => {}
        }
    };

    let (agent_hello, session) =
        agent_respond_handshake(&token, &client_hello).context("E2EE handshake failed")?;
    ws_tx
        .send(Message::Binary(agent_hello.into()))
        .await
        .context("failed to send AgentHello")?;

    let (mut e2e_tx, mut e2e_rx) = session.split();

    // 2. P2P Candidate Discovery + NAT Classification + E2EE Offer Exchange
    let (relay_udp_addrs, is_loopback) =
        resolve_relay_udp_addrs(&relay_ws_base, &udp_rendezvous_ports).await;
    let cert_res = generate_ephemeral_quic_cert();
    let disc_res = bind_and_discover_candidates(
        &token,
        &relay_udp_addrs,
        !is_loopback,
        is_loopback,
    )
    .await;

    let agent_nonce = random_nonce_16()?;
    let (udp_sock_opt, candidates, my_nat, cert_opt) = match (disc_res, cert_res) {
        (Ok(disc), Ok(cert)) => (Some(disc.socket), disc.candidates, disc.nat_type, Some(cert)),
        _ => (None, Vec::new(), NatType::Unknown, None),
    };

    let offer = P2pOffer {
        nonce: agent_nonce,
        candidates: candidates.clone(),
        nat_type: my_nat,
        agent_cert_sha256: cert_opt.as_ref().map(|c| c.sha256),
    };
    send_e2e_ws_frame(&mut ws_tx, &mut e2e_tx, &offer).await?;

    let client_offer_bytes = tokio::time::timeout(
        Duration::from_secs(10),
        recv_e2e_ws_binary(&mut ws_rx, &mut e2e_rx),
    )
    .await
    .map_err(|_| anyhow!("timed out waiting for client P2P offer"))??;
    let client_offer: P2pOffer =
        decode_frame(&client_offer_bytes).context("invalid client P2P offer")?;

    tracing::info!(
        "session={session_id} P2P offers: agent_nat={my_nat:?} agent_cands={candidates:?} | client_nat={:?} client_cands={:?}",
        client_offer.nat_type,
        client_offer.candidates
    );

    // 3. Attempt Simultaneous UDP Hole Punch + Direct Pinned QUIC (with automatic WS Relay fallback)
    let direct_streams = if let (Some(udp_sock), Some(cert)) = (udp_sock_opt, cert_opt)
        && !client_offer.candidates.is_empty()
    {
        let punch_token = derive_punch_token(&client_offer.nonce, &agent_nonce);
        let p2p_session_id = session_id.clone();
        let peer_nat = client_offer.nat_type;
        let punch_timeout = if matches!(my_nat, NatType::Symmetric { .. })
            != matches!(peer_nat, NatType::Symmetric { .. })
        {
            Duration::from_millis(4500)
        } else {
            Duration::from_millis(2400)
        };
        let p2p_fut = async move {
            let Some((punched_sock, peer_addr)) = punch_udp_hole(
                udp_sock,
                &client_offer.candidates,
                my_nat,
                peer_nat,
                PeerRole::Agent,
                &punch_token,
                punch_timeout,
            )
            .await?
            else {
                return Err(anyhow!("UDP hole punch timed out"));
            };
            tracing::info!(
                "P2P UDP hole punched to client {peer_addr} (session={p2p_session_id})"
            );

            let server_cfg = build_quic_server_config(&cert)?;
            let endpoint = create_quic_endpoint(punched_sock, Some(server_cfg))?;
            let incoming = tokio::time::timeout(Duration::from_secs(3), endpoint.accept())
                .await
                .map_err(|_| anyhow!("QUIC accept timed out"))?
                .ok_or_else(|| anyhow!("QUIC endpoint closed"))?;
            let conn = tokio::time::timeout(Duration::from_secs(3), incoming)
                .await
                .map_err(|_| anyhow!("QUIC handshake timed out"))??;

            // Accept Stream 0 (PTY) & Stream 1 (RPC/Stdio) in any order
            let mut pty_pair = None;
            let mut rpc_pair = None;
            for _ in 0..2 {
                let (send, mut recv) =
                    tokio::time::timeout(Duration::from_secs(3), conn.accept_bi())
                        .await
                        .map_err(|_| anyhow!("QUIC stream open timed out"))??;
                let mut kind = [0u8; 1];
                recv.read_exact(&mut kind).await?;
                match kind[0] {
                    STREAM_KIND_PTY => pty_pair = Some((send, recv)),
                    STREAM_KIND_RPC => rpc_pair = Some((send, recv)),
                    other => return Err(anyhow!("unexpected QUIC stream kind {other}")),
                }
            }
            let (pty_tx, pty_rx) = pty_pair.ok_or_else(|| anyhow!("missing PTY QUIC stream"))?;
            let (mut rpc_tx, rpc_rx) =
                rpc_pair.ok_or_else(|| anyhow!("missing RPC QUIC stream"))?;
            // Acknowledge both QUIC streams ready to client
            rpc_tx.write_all(&[0u8]).await?;
            Ok::<DirectQuicStreams, anyhow::Error>(DirectQuicStreams {
                _endpoint: endpoint,
                _conn: conn,
                pty_tx,
                pty_rx,
                rpc_tx,
                rpc_rx,
            })
        };

        tokio::pin!(p2p_fut);
        tokio::select! {
            p2p_res = &mut p2p_fut => {
                match p2p_res {
                    Ok(streams) => {
                        // Drain client's UseDirect signal (best-effort) and close relay WS
                        let _ = tokio::time::timeout(
                            Duration::from_millis(300),
                            recv_e2e_ws_binary(&mut ws_rx, &mut e2e_rx),
                        ).await;
                        let _ = ws_tx.send(Message::Close(None)).await;
                        tracing::info!("session={session_id} upgraded to Direct P2P QUIC (relay WS closed)");
                        Some(streams)
                    }
                    Err(err) => {
                        tracing::info!("session={session_id} P2P unavailable ({err:#}); falling back to E2EE WS relay");
                        let _ = send_e2e_ws_frame(&mut ws_tx, &mut e2e_tx, &P2pSignal::UseRelay).await;
                        // Wait for client's matching UseRelay ack so WS frame stream stays aligned
                        let _ = tokio::time::timeout(
                            Duration::from_secs(5),
                            recv_e2e_ws_binary(&mut ws_rx, &mut e2e_rx),
                        ).await?;
                        None
                    }
                }
            }
            ws_sig = recv_e2e_ws_binary(&mut ws_rx, &mut e2e_rx) => {
                let bytes = ws_sig?;
                let sig: P2pSignal = decode_frame(&bytes).unwrap_or(P2pSignal::UseRelay);
                if sig == P2pSignal::UseRelay {
                    let _ = send_e2e_ws_frame(&mut ws_tx, &mut e2e_tx, &P2pSignal::UseRelay).await;
                    tracing::info!("session={session_id} client selected E2EE WS relay fallback");
                    None
                } else {
                    // Client already sent UseDirect; await our QUIC accept briefly
                    match tokio::time::timeout(Duration::from_secs(2), p2p_fut).await {
                        Ok(Ok(streams)) => {
                            let _ = ws_tx.send(Message::Close(None)).await;
                            Some(streams)
                        }
                        _ => return Err(anyhow!("client selected direct QUIC but agent accept failed")),
                    }
                }
            }
        }
    } else {
        let _ = send_e2e_ws_frame(&mut ws_tx, &mut e2e_tx, &P2pSignal::UseRelay).await;
        let _ = tokio::time::timeout(
            Duration::from_secs(5),
            recv_e2e_ws_binary(&mut ws_rx, &mut e2e_rx),
        )
        .await??;
        None
    };

    // 4. Shared Session State (PTYs + Stdio + RPC dispatch)
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<AgentFrame>();
    let ptys: Arc<Mutex<HashMap<u64, Arc<LocalPty>>>> = Arc::new(Mutex::new(HashMap::new()));
    let stdios: Arc<Mutex<HashMap<u64, Arc<LocalStdio>>>> = Arc::new(Mutex::new(HashMap::new()));
    let next_pty_id = Arc::new(AtomicU64::new(1));
    let next_proc_id = Arc::new(AtomicU64::new(1));

    if let Some(quic) = direct_streams {
        // Dual-stream QUIC mode: interactive PTY frames travel on dedicated Stream 0,
        // RPC & LSP Stdio frames travel on dedicated Stream 1 (zero head-of-line blocking!).
        let DirectQuicStreams {
            _endpoint,
            _conn,
            mut pty_tx,
            mut pty_rx,
            mut rpc_tx,
            mut rpc_rx,
        } = quic;

        let (pty_out_tx, mut pty_out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (rpc_out_tx, mut rpc_out_rx) = mpsc::unbounded_channel::<Vec<u8>>();

        let router_task = tokio::spawn(async move {
            while let Some(frame) = out_rx.recv().await {
                let is_pty = matches!(
                    frame,
                    AgentFrame::PtyOutput { .. } | AgentFrame::PtyExited { .. }
                );
                let Ok(bytes) = encode_frame(&frame) else {
                    continue;
                };
                if is_pty {
                    if pty_out_tx.send(bytes).is_err() {
                        break;
                    }
                } else if rpc_out_tx.send(bytes).is_err() {
                    break;
                }
            }
        });

        let pty_writer = tokio::spawn(async move {
            while let Some(bytes) = pty_out_rx.recv().await {
                if write_quic_frame(&mut pty_tx, &bytes).await.is_err() {
                    break;
                }
            }
            let _ = pty_tx.finish();
        });

        let rpc_writer = tokio::spawn(async move {
            while let Some(bytes) = rpc_out_rx.recv().await {
                if write_quic_frame(&mut rpc_tx, &bytes).await.is_err() {
                    break;
                }
            }
            let _ = rpc_tx.finish();
        });

        let pty_reader = {
            let out_tx = out_tx.clone();
            let ptys = Arc::clone(&ptys);
            let stdios = Arc::clone(&stdios);
            let next_pty_id = Arc::clone(&next_pty_id);
            let next_proc_id = Arc::clone(&next_proc_id);
            let default_root = default_root.clone();
            tokio::spawn(async move {
                while let Ok(Some(bytes)) = read_quic_frame(&mut pty_rx).await {
                    let Ok(frame) = decode_frame::<ClientFrame>(&bytes) else {
                        break;
                    };
                    handle_client_frame(
                        frame,
                        &default_root,
                        &ptys,
                        &stdios,
                        &next_pty_id,
                        &next_proc_id,
                        &out_tx,
                    )
                    .await;
                }
            })
        };

        let rpc_reader = {
            let out_tx = out_tx.clone();
            let ptys = Arc::clone(&ptys);
            let stdios = Arc::clone(&stdios);
            let next_pty_id = Arc::clone(&next_pty_id);
            let next_proc_id = Arc::clone(&next_proc_id);
            let default_root = default_root.clone();
            tokio::spawn(async move {
                while let Ok(Some(bytes)) = read_quic_frame(&mut rpc_rx).await {
                    let Ok(frame) = decode_frame::<ClientFrame>(&bytes) else {
                        break;
                    };
                    handle_client_frame(
                        frame,
                        &default_root,
                        &ptys,
                        &stdios,
                        &next_pty_id,
                        &next_proc_id,
                        &out_tx,
                    )
                    .await;
                }
            })
        };

        tokio::select! {
            _ = pty_reader => {}
            _ = rpc_reader => {}
        }

        drop(out_tx);
        let _ = router_task.await;
        pty_writer.abort();
        rpc_writer.abort();
        _conn.close(0u32.into(), b"session ended");
        drop(_endpoint);
    } else {
        // E2EE WebSocket Relay Fallback mode
        let writer_task = tokio::spawn(async move {
            while let Some(frame) = out_rx.recv().await {
                let Ok(plain) = encode_frame(&frame) else {
                    continue;
                };
                let Ok(ct) = e2e_tx.encrypt(&plain) else {
                    break;
                };
                if ws_tx.send(Message::Binary(ct.into())).await.is_err() {
                    break;
                }
            }
            let _ = ws_tx.send(Message::Close(None)).await;
        });

        while let Some(msg) = ws_rx.next().await {
            match msg {
                Ok(Message::Binary(ct)) => {
                    let plain = match e2e_rx.decrypt(&ct) {
                        Ok(p) => p,
                        Err(e) => {
                            tracing::warn!("tunnel decrypt error (session={session_id}): {e}");
                            break;
                        }
                    };
                    let frame: ClientFrame = match decode_frame(&plain) {
                        Ok(f) => f,
                        Err(e) => {
                            tracing::warn!("tunnel decode error (session={session_id}): {e}");
                            break;
                        }
                    };
                    handle_client_frame(
                        frame,
                        &default_root,
                        &ptys,
                        &stdios,
                        &next_pty_id,
                        &next_proc_id,
                        &out_tx,
                    )
                    .await;
                }
                Ok(Message::Close(_)) | Err(_) => break,
                _ => {}
            }
        }

        drop(out_tx);
        let _ = writer_task.await;
    }

    // Clean up all PTY and stdio children spawned during this tunnel session
    for (_, pty) in ptys.lock().await.drain() {
        pty.kill();
    }
    for (_, proc) in stdios.lock().await.drain() {
        proc.kill();
    }
    Ok(())
}

async fn handle_client_frame(
    frame: ClientFrame,
    default_root: &str,
    ptys: &Arc<Mutex<HashMap<u64, Arc<LocalPty>>>>,
    stdios: &Arc<Mutex<HashMap<u64, Arc<LocalStdio>>>>,
    next_pty_id: &Arc<AtomicU64>,
    next_proc_id: &Arc<AtomicU64>,
    out_tx: &mpsc::UnboundedSender<AgentFrame>,
) {
    match frame {
        ClientFrame::Ping => {
            let _ = out_tx.send(AgentFrame::Pong);
        }
        ClientFrame::PtyInput { pty_id, data } => {
            if let Some(pty) = ptys.lock().await.get(&pty_id).cloned() {
                tokio::task::spawn_blocking(move || pty.write(&data));
            }
        }
        ClientFrame::PtyResize { pty_id, cols, rows } => {
            if let Some(pty) = ptys.lock().await.get(&pty_id).cloned() {
                pty.schedule_resize(cols, rows);
            }
        }
        ClientFrame::PtyClose { pty_id } => {
            if let Some(pty) = ptys.lock().await.remove(&pty_id) {
                pty.kill();
            }
        }
        ClientFrame::StdioInput { proc_id, data } => {
            if let Some(proc) = stdios.lock().await.get(&proc_id).cloned() {
                proc.write(data);
            }
        }
        ClientFrame::StdioClose { proc_id } => {
            if let Some(proc) = stdios.lock().await.remove(&proc_id) {
                proc.kill();
            }
        }
        ClientFrame::Request { id, request } => {
            let out_tx = out_tx.clone();
            let ptys = Arc::clone(ptys);
            let stdios = Arc::clone(stdios);
            let next_pty_id = Arc::clone(next_pty_id);
            let next_proc_id = Arc::clone(next_proc_id);
            let default_root = default_root.to_string();
            tokio::spawn(async move {
                let result = dispatch_rpc(
                    request,
                    &default_root,
                    &ptys,
                    &stdios,
                    &next_pty_id,
                    &next_proc_id,
                    &out_tx,
                )
                .await
                .map_err(|e| format!("{e:#}"));
                let _ = out_tx.send(AgentFrame::Response { id, result });
            });
        }
    }
}

async fn dispatch_rpc(
    req: RpcRequest,
    default_root: &str,
    ptys: &Arc<Mutex<HashMap<u64, Arc<LocalPty>>>>,
    stdios: &Arc<Mutex<HashMap<u64, Arc<LocalStdio>>>>,
    next_pty_id: &AtomicU64,
    next_proc_id: &AtomicU64,
    out_tx: &mpsc::UnboundedSender<AgentFrame>,
) -> Result<RpcResponse> {
    match req {
        RpcRequest::ListDir { path } => Ok(RpcResponse::Entries(fs_ops::list_dir(&path).await?)),
        RpcRequest::Stat { path } => Ok(RpcResponse::Entry(fs_ops::stat(&path).await?)),
        RpcRequest::ReadFile { path } => Ok(RpcResponse::Bytes(fs_ops::read_file(&path).await?)),
        RpcRequest::WriteFile { path, data } => {
            fs_ops::write_file(&path, &data).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::CreateFile { path } => {
            fs_ops::create_file(&path).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::CreateDir { path } => {
            fs_ops::create_dir(&path).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::Rename { from, to } => {
            fs_ops::rename(&from, &to).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::RemoveFile { path } => {
            fs_ops::remove_file(&path).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::RemoveDir { path } => {
            fs_ops::remove_dir(&path).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::ResolveHomeDir => Ok(RpcResponse::Path(default_root.to_string())),
        RpcRequest::OpenPty { cols, rows, cwd } => {
            let pty_id = next_pty_id.fetch_add(1, Ordering::Relaxed);
            let effective_cwd = cwd
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(Some(default_root))
                .map(String::from);
            let pty_out_tx = out_tx.clone();
            let pty = tokio::task::spawn_blocking(move || {
                LocalPty::spawn(pty_id, cols, rows, effective_cwd.as_deref(), pty_out_tx)
            })
            .await
            .context("PTY spawn task panicked")??;
            ptys.lock().await.insert(pty_id, Arc::new(pty));
            Ok(RpcResponse::PtyOpened { pty_id })
        }
        RpcRequest::ExecCommand { command, cwd } => {
            let (stdout, stderr, exit_status) =
                pty_ops::exec_command(&command, cwd.as_deref()).await?;
            Ok(RpcResponse::ExecOutput {
                stdout,
                stderr,
                exit_status,
            })
        }
        RpcRequest::SpawnStdio { command, cwd } => {
            let proc_id = next_proc_id.fetch_add(1, Ordering::Relaxed);
            let effective_cwd = cwd
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(Some(default_root));
            let proc = Arc::new(LocalStdio::spawn(
                proc_id,
                &command,
                effective_cwd,
                out_tx.clone(),
            )?);
            stdios.lock().await.insert(proc_id, proc);
            Ok(RpcResponse::StdioSpawned { proc_id })
        }
    }
}
