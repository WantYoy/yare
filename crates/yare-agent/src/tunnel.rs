use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use yare_protocol::{
    AgentFrame, ClientFrame, NatType, P2pOffer, PeerRole, RpcRequest, RpcResponse,
    STREAM_KIND_PTY, STREAM_KIND_RPC, agent_respond_handshake, bind_and_discover_candidates,
    build_quic_server_config, create_quic_endpoint, decode_frame, derive_punch_token,
    encode_frame, generate_ephemeral_quic_cert, punch_udp_hole, random_nonce_16, read_quic_frame,
    write_quic_frame,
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

/// Three-tier priority outbound sender:
/// - `hi`: interactive PTY (`PtyOutput` / `PtyExited` / `Pong` / `P2pOffer`)
/// - `mid`: small responsive RPC replies (<= 64 KiB: `ListDir`, `Stat`, small files like `.bashrc`)
/// - `lo`: large file payloads (> 64 KiB) & bulk LSP Stdio traffic
#[derive(Clone)]
struct AgentOutTx {
    hi: mpsc::UnboundedSender<AgentFrame>,
    mid: mpsc::UnboundedSender<AgentFrame>,
    lo: mpsc::UnboundedSender<AgentFrame>,
}

const SMALL_RPC_PRIORITY_BYTES: usize = 64 * 1024;

struct DirectQuicWriters {
    pty_tx: quinn::SendStream,
    rpc_tx: quinn::SendStream,
}

struct DirectQuicReaders {
    _endpoint: quinn::Endpoint,
    conn: quinn::Connection,
    pty_rx: quinn::RecvStream,
    rpc_rx: quinn::RecvStream,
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

    // 1. E2EE Handshake (ClientHello -> AgentHello) — tunnel becomes IMMEDIATELY live!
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

    // 2. Priority Three-Tier Queue + Seamless Live WS -> Direct QUIC Cutover Channels
    let (hi_tx, mut hi_rx) = mpsc::unbounded_channel::<AgentFrame>();
    let (mid_tx, mut mid_rx) = mpsc::unbounded_channel::<AgentFrame>();
    let (lo_tx, mut lo_rx) = mpsc::unbounded_channel::<AgentFrame>();
    let out_tx = AgentOutTx {
        hi: hi_tx,
        mid: mid_tx,
        lo: lo_tx,
    };

    let (writer_upgrade_tx, writer_upgrade_rx) = oneshot::channel::<DirectQuicWriters>();
    let (reader_upgrade_tx, reader_upgrade_rx) = oneshot::channel::<DirectQuicReaders>();
    let (client_offer_tx, client_offer_rx) = oneshot::channel::<P2pOffer>();
    let client_offer_slot = Arc::new(Mutex::new(Some(client_offer_tx)));
    let upgraded_to_quic = Arc::new(AtomicBool::new(false));

    // Writer task: starts in E2EE WS mode with strict biased PTY priority; seamlessly cuts over
    // to dual-stream QUIC (Stream 0 priority=10 for PTY, Stream 1 priority=0 for RPC/Stdio).
    let writer_task = tokio::spawn(async move {
        let mut upgrade_opt = Some(writer_upgrade_rx);
        let quic_writers = loop {
            tokio::select! {
                biased;
                res = async {
                    match &mut upgrade_opt {
                        Some(rx) => rx.await,
                        None => std::future::pending().await,
                    }
                } => {
                    upgrade_opt = None;
                    if let Ok(q) = res {
                        if let Ok(plain) = encode_frame(&AgentFrame::SwitchToDirect)
                            && let Ok(ct) = e2e_tx.encrypt(&plain)
                        {
                            let _ = ws_tx.send(Message::Binary(ct.into())).await;
                        }
                        let _ = ws_tx.send(Message::Close(None)).await;
                        break Some(q);
                    }
                }
                frame = hi_rx.recv() => {
                    let Some(frame) = frame else { break None };
                    let Ok(plain) = encode_frame(&frame) else { continue };
                    let Ok(ct) = e2e_tx.encrypt(&plain) else { break None };
                    if ws_tx.send(Message::Binary(ct.into())).await.is_err() {
                        break None;
                    }
                }
                frame = mid_rx.recv() => {
                    let Some(frame) = frame else { break None };
                    let Ok(plain) = encode_frame(&frame) else { continue };
                    let Ok(ct) = e2e_tx.encrypt(&plain) else { break None };
                    if ws_tx.send(Message::Binary(ct.into())).await.is_err() {
                        break None;
                    }
                }
                frame = lo_rx.recv() => {
                    let Some(frame) = frame else { break None };
                    let Ok(plain) = encode_frame(&frame) else { continue };
                    let Ok(ct) = e2e_tx.encrypt(&plain) else { break None };
                    if ws_tx.send(Message::Binary(ct.into())).await.is_err() {
                        break None;
                    }
                }
            }
        };

        if let Some(DirectQuicWriters {
            mut pty_tx,
            mut rpc_tx,
        }) = quic_writers
        {
            let _ = pty_tx.set_priority(10);
            let _ = rpc_tx.set_priority(0);
            let pty_w = tokio::spawn(async move {
                while let Some(frame) = hi_rx.recv().await {
                    let Ok(bytes) = encode_frame(&frame) else {
                        continue;
                    };
                    if write_quic_frame(&mut pty_tx, &bytes).await.is_err() {
                        break;
                    }
                }
                let _ = pty_tx.finish();
            });
            let rpc_w = tokio::spawn(async move {
                let mut mid_closed = false;
                let mut lo_closed = false;
                while !(mid_closed && lo_closed) {
                    let frame = tokio::select! {
                        biased;
                        res = mid_rx.recv(), if !mid_closed => {
                            match res {
                                Some(f) => f,
                                None => { mid_closed = true; continue; }
                            }
                        }
                        res = lo_rx.recv(), if !lo_closed => {
                            match res {
                                Some(f) => f,
                                None => { lo_closed = true; continue; }
                            }
                        }
                    };
                    let Ok(bytes) = encode_frame(&frame) else {
                        continue;
                    };
                    if write_quic_frame(&mut rpc_tx, &bytes).await.is_err() {
                        break;
                    }
                }
                let _ = rpc_tx.finish();
            });
            let _ = tokio::join!(pty_w, rpc_w);
        } else {
            let _ = ws_tx.send(Message::Close(None)).await;
        }
    });

    // 3. Background Non-Blocking P2P Direct QUIC Upgrader (never delays session startup!)
    let p2p_task = {
        let out_tx_p2p = out_tx.clone();
        let relay_ws_p2p = relay_ws_base.clone();
        let token_p2p = token.clone();
        let session_p2p = session_id.clone();
        let ports_p2p = udp_rendezvous_ports.clone();
        let upgraded_flag = Arc::clone(&upgraded_to_quic);
        tokio::spawn(async move {
            let (relay_udp_addrs, is_loopback) =
                resolve_relay_udp_addrs(&relay_ws_p2p, &ports_p2p).await;
            let Ok(cert) = generate_ephemeral_quic_cert() else {
                return;
            };
            let Ok(disc) = bind_and_discover_candidates(
                &token_p2p,
                &relay_udp_addrs,
                !is_loopback,
                is_loopback,
            )
            .await
            else {
                return;
            };
            let Ok(agent_nonce) = random_nonce_16() else {
                return;
            };

            let offer = P2pOffer {
                nonce: agent_nonce,
                candidates: disc.candidates.clone(),
                nat_type: disc.nat_type,
                agent_cert_sha256: Some(cert.sha256),
            };
            if out_tx_p2p.hi.send(AgentFrame::P2pOffer(offer)).is_err() {
                return;
            }
            drop(out_tx_p2p);

            let Ok(Ok(client_offer)) =
                tokio::time::timeout(Duration::from_secs(6), client_offer_rx).await
            else {
                return;
            };
            if client_offer.candidates.is_empty() {
                return;
            }

            tracing::info!(
                "session={session_p2p} background P2P offers: agent_nat={:?} agent_cands={:?} | client_nat={:?} client_cands={:?}",
                disc.nat_type,
                disc.candidates,
                client_offer.nat_type,
                client_offer.candidates
            );

            let punch_token = derive_punch_token(&client_offer.nonce, &agent_nonce);
            let punch_timeout = if matches!(disc.nat_type, NatType::Symmetric { .. })
                != matches!(client_offer.nat_type, NatType::Symmetric { .. })
            {
                Duration::from_millis(3200)
            } else {
                Duration::from_millis(2000)
            };

            let Ok(Some((punched_sock, peer_addr))) = punch_udp_hole(
                disc.socket,
                &client_offer.candidates,
                disc.nat_type,
                client_offer.nat_type,
                PeerRole::Agent,
                &punch_token,
                punch_timeout,
            )
            .await
            else {
                tracing::info!(
                    "session={session_p2p} background P2P punch timed out; continuing cleanly on priority E2EE WS relay"
                );
                return;
            };

            tracing::info!("P2P UDP hole punched to client {peer_addr} (session={session_p2p})");

            let Ok(server_cfg) = build_quic_server_config(&cert) else {
                return;
            };
            let Ok(endpoint) = create_quic_endpoint(punched_sock, Some(server_cfg)) else {
                return;
            };
            let Ok(Some(incoming)) =
                tokio::time::timeout(Duration::from_secs(3), endpoint.accept()).await
            else {
                return;
            };
            let Ok(Ok(conn)) = tokio::time::timeout(Duration::from_secs(3), incoming).await else {
                return;
            };

            let mut pty_pair = None;
            let mut rpc_pair = None;
            for _ in 0..2 {
                let Ok(Ok((send, mut recv))) =
                    tokio::time::timeout(Duration::from_secs(3), conn.accept_bi()).await
                else {
                    return;
                };
                let mut kind = [0u8; 1];
                if recv.read_exact(&mut kind).await.is_err() {
                    return;
                }
                match kind[0] {
                    STREAM_KIND_PTY => pty_pair = Some((send, recv)),
                    STREAM_KIND_RPC => rpc_pair = Some((send, recv)),
                    _ => return,
                }
            }
            let (Some((pty_tx, pty_rx)), Some((mut rpc_tx, rpc_rx))) = (pty_pair, rpc_pair) else {
                return;
            };
            if rpc_tx.write_all(&[0u8]).await.is_err() {
                return;
            }

            upgraded_flag.store(true, Ordering::Release);
            let _ = reader_upgrade_tx.send(DirectQuicReaders {
                _endpoint: endpoint,
                conn,
                pty_rx,
                rpc_rx,
            });
            let _ = writer_upgrade_tx.send(DirectQuicWriters { pty_tx, rpc_tx });
            tracing::info!(
                "session={session_p2p} seamlessly upgraded live session to Direct P2P QUIC (relay WS closing)"
            );
        })
    };

    // 4. Shared Session State (PTYs + Stdio + RPC dispatch — persists across live WS->QUIC cutover!)
    let ptys: Arc<Mutex<HashMap<u64, Arc<LocalPty>>>> = Arc::new(Mutex::new(HashMap::new()));
    let stdios: Arc<Mutex<HashMap<u64, Arc<LocalStdio>>>> = Arc::new(Mutex::new(HashMap::new()));
    let next_pty_id = Arc::new(AtomicU64::new(1));
    let next_proc_id = Arc::new(AtomicU64::new(1));

    // Spawn WS reader draining until disconnect or ClientFrame::SwitchToDirect barrier
    let mut ws_reader_task = {
        let out_tx = out_tx.clone();
        let ptys = Arc::clone(&ptys);
        let stdios = Arc::clone(&stdios);
        let next_pty_id = Arc::clone(&next_pty_id);
        let next_proc_id = Arc::clone(&next_proc_id);
        let default_root = default_root.clone();
        let offer_slot = Arc::clone(&client_offer_slot);
        let sess_log = session_id.clone();
        tokio::spawn(async move {
            let mut saw_switch = false;
            while let Some(msg) = ws_rx.next().await {
                match msg {
                    Ok(Message::Binary(ct)) => {
                        let plain = match e2e_rx.decrypt(&ct) {
                            Ok(p) => p,
                            Err(e) => {
                                tracing::warn!("tunnel decrypt error (session={sess_log}): {e}");
                                break;
                            }
                        };
                        let frame: ClientFrame = match decode_frame(&plain) {
                            Ok(f) => f,
                            Err(e) => {
                                tracing::warn!("tunnel decode error (session={sess_log}): {e}");
                                break;
                            }
                        };
                        match frame {
                            ClientFrame::P2pOffer(offer) => {
                                if let Some(tx) = offer_slot.lock().await.take() {
                                    let _ = tx.send(offer);
                                }
                            }
                            ClientFrame::SwitchToDirect => {
                                saw_switch = true;
                                break;
                            }
                            other => {
                                handle_client_frame(
                                    other,
                                    &default_root,
                                    &ptys,
                                    &stdios,
                                    &next_pty_id,
                                    &next_proc_id,
                                    &out_tx,
                                )
                                .await;
                            }
                        }
                    }
                    Ok(Message::Close(_)) | Err(_) => break,
                    _ => {}
                }
            }
            saw_switch
        })
    };

    // Wait for EITHER WS session end OR live QUIC upgrade!
    let ws_reader_abort = ws_reader_task.abort_handle();
    let mut reader_upgrade_rx = reader_upgrade_rx;
    let (quic_readers_opt, ws_finished) = tokio::select! {
        quic_res = &mut reader_upgrade_rx => (quic_res.ok(), false),
        ws_res = &mut ws_reader_task => {
            let saw_switch = ws_res.unwrap_or(false);
            let quic = if saw_switch || upgraded_to_quic.load(Ordering::Acquire) {
                tokio::time::timeout(Duration::from_secs(3), reader_upgrade_rx)
                    .await
                    .ok()
                    .and_then(Result::ok)
            } else {
                p2p_task.abort();
                None
            };
            (quic, true)
        }
    };

    if let Some(DirectQuicReaders {
        _endpoint,
        conn,
        mut pty_rx,
        mut rpc_rx,
    }) = quic_readers_opt
    {
        // Let ws_reader_task finish draining any pre-barrier WS frames in background (up to 2s)
        let ws_drain = if !ws_finished {
            let abort_after_drain = ws_reader_abort.clone();
            Some(tokio::spawn(async move {
                if tokio::time::timeout(Duration::from_secs(2), ws_reader_task)
                    .await
                    .is_err()
                {
                    abort_after_drain.abort();
                }
            }))
        } else {
            None
        };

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

        ws_reader_abort.abort();
        if let Some(d) = ws_drain {
            d.abort();
        }
        conn.close(0u32.into(), b"session ended");
        drop(_endpoint);
    }

    p2p_task.abort();
    // Clean up all PTY and stdio children spawned during this session
    for (_, pty) in ptys.lock().await.drain() {
        pty.kill();
    }
    for (_, proc) in stdios.lock().await.drain() {
        proc.kill();
    }
    drop(out_tx);
    let _ = writer_task.await;
    Ok(())
}

async fn handle_client_frame(
    frame: ClientFrame,
    default_root: &str,
    ptys: &Arc<Mutex<HashMap<u64, Arc<LocalPty>>>>,
    stdios: &Arc<Mutex<HashMap<u64, Arc<LocalStdio>>>>,
    next_pty_id: &Arc<AtomicU64>,
    next_proc_id: &Arc<AtomicU64>,
    out_tx: &AgentOutTx,
) {
    match frame {
        ClientFrame::Ping => {
            let _ = out_tx.hi.send(AgentFrame::Pong);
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
        ClientFrame::P2pOffer(_) | ClientFrame::SwitchToDirect => {}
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
                let is_large_payload = matches!(
                    &result,
                    Ok(RpcResponse::Bytes(b)) if b.len() > SMALL_RPC_PRIORITY_BYTES
                ) || matches!(
                    &result,
                    Ok(RpcResponse::ExecOutput { stdout, stderr, .. })
                        if stdout.len() + stderr.len() > SMALL_RPC_PRIORITY_BYTES
                );
                let frame = AgentFrame::Response { id, result };
                if is_large_payload {
                    let _ = out_tx.lo.send(frame);
                } else {
                    let _ = out_tx.mid.send(frame);
                }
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
    out_tx: &AgentOutTx,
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
            // Interactive PTY output goes onto the HIGH-PRIORITY channel!
            let pty_out_tx = out_tx.hi.clone();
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
            // Bulk LSP Stdio goes onto the normal-priority channel so PTY never stalls
            let proc = Arc::new(LocalStdio::spawn(
                proc_id,
                &command,
                effective_cwd,
                out_tx.lo.clone(),
            )?);
            stdios.lock().await.insert(proc_id, proc);
            Ok(RpcResponse::StdioSpawned { proc_id })
        }
    }
}
