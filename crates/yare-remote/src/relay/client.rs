use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio_rustls::TlsConnector;
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use yare_protocol::{
    AgentFrame, ClientFrame, ClientHandshake, ClientTunnelSetup, E2eReceiver, E2eSender,
    MachineInfo, NatType, P2pOffer, P2pSignal, PeerRole, RpcEntryKind, RpcRemoteEntry, RpcRequest,
    RpcResponse, STREAM_KIND_PTY, STREAM_KIND_RPC, bind_and_discover_candidates,
    build_quic_client_config, create_quic_endpoint, decode_frame, derive_punch_token,
    encode_frame, punch_udp_hole, random_nonce_16, read_quic_frame, write_quic_frame,
};

use crate::backend::RemoteBackend;
use crate::types::{
    ConnectionInfo, EntryKind, ExecOutput, PtyCommand, PtyEvent, PtySession, PtyWriter,
    RemoteEntry, StdioCommand, StdioEvent, StdioSession, StdioWriter,
};

fn ensure_rustls_ring() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub fn normalize_relay_ws_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        trimmed.to_string()
    } else {
        format!("ws://{trimmed}")
    }
}

pub fn normalize_relay_http_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("ws://") {
        format!("http://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    }
}

struct ParsedHttpUrl {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_http_url(url: &str) -> Result<ParsedHttpUrl> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        bail!("unsupported relay URL scheme: `{url}`");
    };

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, "/".to_string()),
    };

    let default_port = if https { 443 } else { 80 };
    let (host, port) = if let Some(idx) = authority.rfind(':') {
        if let Ok(p) = authority[idx + 1..].parse::<u16>() {
            (authority[..idx].to_string(), p)
        } else {
            (authority.to_string(), default_port)
        }
    } else {
        (authority.to_string(), default_port)
    };

    if host.is_empty() {
        bail!("empty host in relay URL `{url}`");
    }

    Ok(ParsedHttpUrl {
        https,
        host,
        port,
        path,
    })
}

fn decode_chunked_body(raw: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(rel_crlf) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = std::str::from_utf8(&raw[pos..pos + rel_crlf])
            .context("invalid chunk size header")?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_len = usize::from_str_radix(size_line, 16)
            .with_context(|| format!("invalid hex chunk length `{size_line}`"))?;
        pos += rel_crlf + 2;
        if chunk_len == 0 {
            break;
        }
        if pos + chunk_len > raw.len() {
            bail!("truncated HTTP chunked response");
        }
        out.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
        if raw.get(pos..pos + 2) == Some(b"\r\n") {
            pos += 2;
        }
    }
    Ok(out)
}

async fn http_get_authenticated(url: &str, token: &str) -> Result<Vec<u8>> {
    ensure_rustls_ring();
    let parsed = parse_http_url(url)?;
    let host_header = if (parsed.https && parsed.port == 443) || (!parsed.https && parsed.port == 80)
    {
        parsed.host.clone()
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };

    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
        parsed.path, host_header, token
    );

    let tcp = tokio::time::timeout(
        Duration::from_secs(12),
        TcpStream::connect((parsed.host.as_str(), parsed.port)),
    )
    .await
    .map_err(|_| anyhow!("timed out connecting to relay {}:{}", parsed.host, parsed.port))?
    .with_context(|| format!("failed to connect to relay {}:{}", parsed.host, parsed.port))?;

    let mut raw_resp = Vec::new();
    if parsed.https {
        let mut root_store = rustls::RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls_cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .context("failed to configure TLS protocol versions")?
            .with_root_certificates(root_store)
            .with_no_client_auth();
        let connector = TlsConnector::from(Arc::new(tls_cfg));
        let server_name = ServerName::try_from(parsed.host.clone())
            .map_err(|_| anyhow!("invalid TLS hostname `{}`", parsed.host))?;
        let mut tls_stream = connector
            .connect(server_name, tcp)
            .await
            .context("TLS handshake with relay failed")?;
        tls_stream.write_all(request.as_bytes()).await?;
        tls_stream.read_to_end(&mut raw_resp).await?;
    } else {
        let mut stream = tcp;
        stream.write_all(request.as_bytes()).await?;
        stream.read_to_end(&mut raw_resp).await?;
    }

    let Some(header_end) = raw_resp.windows(4).position(|w| w == b"\r\n\r\n") else {
        bail!("malformed HTTP response from relay");
    };
    let header_str = std::str::from_utf8(&raw_resp[..header_end])
        .context("non-UTF8 HTTP response headers from relay")?;
    let mut lines = header_str.lines();
    let status_line = lines.next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    if status_code == 401 {
        bail!("relay authentication failed (401 Unauthorized — check Relay Token)");
    }
    if status_code != 200 {
        bail!("relay returned HTTP {status_code} ({status_line})");
    }

    let is_chunked = lines.any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });

    let body = &raw_resp[header_end + 4..];
    if is_chunked {
        decode_chunked_body(body)
    } else {
        Ok(body.to_vec())
    }
}

/// Fetches the live list of online cloud computers registered on `yare-relay`.
pub async fn list_online_machines(relay_url: &str, token: &str) -> Result<Vec<MachineInfo>> {
    if relay_url.trim().is_empty() {
        bail!("relay URL cannot be empty");
    }
    if token.trim().is_empty() {
        bail!("relay token cannot be empty");
    }
    let base_http = normalize_relay_http_url(relay_url);
    let url = format!("{base_http}/machines");
    let bytes = http_get_authenticated(&url, token).await?;
    let machines: Vec<MachineInfo> =
        serde_json::from_slice(&bytes).context("failed to parse online machines JSON")?;
    Ok(machines)
}

fn percent_encode_query_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn map_rpc_entry(e: RpcRemoteEntry) -> RemoteEntry {
    RemoteEntry {
        name: e.name,
        path: e.path,
        kind: match e.kind {
            RpcEntryKind::File => EntryKind::File,
            RpcEntryKind::Directory => EntryKind::Directory,
            RpcEntryKind::Symlink => EntryKind::Symlink,
            RpcEntryKind::Other => EntryKind::Other,
        },
        size: e.size,
        modified_epoch_secs: e.modified_epoch_secs,
        permissions: e.permissions,
    }
}

enum PtySlot {
    Buffered(Vec<PtyEvent>),
    Active(mpsc::UnboundedSender<PtyEvent>),
}

enum StdioSlot {
    Buffered(Vec<StdioEvent>),
    Active(mpsc::UnboundedSender<StdioEvent>),
}

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<RpcResponse, String>>>>>;
type PtyMap = Arc<Mutex<HashMap<u64, PtySlot>>>;
type StdioMap = Arc<Mutex<HashMap<u64, StdioSlot>>>;

/// End-to-End Encrypted Relay implementation of `RemoteBackend`.
/// Connects to a NAT / no-public-IP cloud computer running `yare-agent` through `yare-relay`.
pub struct RelayBackend {
    out_tx: mpsc::UnboundedSender<ClientFrame>,
    pending: PendingMap,
    ptys: PtyMap,
    stdios: StdioMap,
    next_req_id: AtomicU64,
    info: ConnectionInfo,
}

struct DirectClientQuic {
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
            Some(Ok(Message::Close(_))) | None => return Err(anyhow!("relay tunnel closed")),
            Some(Err(e)) => return Err(anyhow!("relay WS error: {e}")),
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

async fn resolve_relay_udp_addrs(host: &str, udp_ports: &[u16]) -> (Vec<SocketAddr>, bool) {
    let is_loopback = matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]");
    if host.is_empty() || udp_ports.is_empty() {
        return (Vec::new(), is_loopback);
    }
    let ip_opt = tokio::time::timeout(
        Duration::from_millis(300),
        tokio::net::lookup_host((host, udp_ports[0])),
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

async fn dispatch_agent_frame(
    frame: AgentFrame,
    pending: &PendingMap,
    ptys: &PtyMap,
    stdios: &StdioMap,
) {
    match frame {
        AgentFrame::Response { id, result } => {
            if let Some(tx) = pending.lock().await.remove(&id) {
                let _ = tx.send(result);
            }
        }
        AgentFrame::PtyOutput { pty_id, data } => {
            let mut map = ptys.lock().await;
            match map.get_mut(&pty_id) {
                Some(PtySlot::Active(tx)) => {
                    let _ = tx.send(PtyEvent::Output(data));
                }
                Some(PtySlot::Buffered(buf)) => {
                    if buf.len() < 256 {
                        buf.push(PtyEvent::Output(data));
                    }
                }
                None => {
                    map.insert(pty_id, PtySlot::Buffered(vec![PtyEvent::Output(data)]));
                }
            }
        }
        AgentFrame::PtyExited { pty_id, exit_code } => {
            let mut map = ptys.lock().await;
            match map.remove(&pty_id) {
                Some(PtySlot::Active(tx)) => {
                    let _ = tx.send(PtyEvent::Exited(exit_code));
                }
                Some(PtySlot::Buffered(mut buf)) => {
                    buf.push(PtyEvent::Exited(exit_code));
                    map.insert(pty_id, PtySlot::Buffered(buf));
                }
                None => {
                    map.insert(pty_id, PtySlot::Buffered(vec![PtyEvent::Exited(exit_code)]));
                }
            }
        }
        AgentFrame::Pong => {}
        AgentFrame::StdioStdout { proc_id, data } => {
            let mut map = stdios.lock().await;
            match map.get_mut(&proc_id) {
                Some(StdioSlot::Active(tx)) => {
                    let _ = tx.send(StdioEvent::Stdout(data));
                }
                Some(StdioSlot::Buffered(buf)) => {
                    if buf.len() < 256 {
                        buf.push(StdioEvent::Stdout(data));
                    }
                }
                None => {
                    map.insert(proc_id, StdioSlot::Buffered(vec![StdioEvent::Stdout(data)]));
                }
            }
        }
        AgentFrame::StdioStderr { proc_id, data } => {
            let mut map = stdios.lock().await;
            match map.get_mut(&proc_id) {
                Some(StdioSlot::Active(tx)) => {
                    let _ = tx.send(StdioEvent::Stderr(data));
                }
                Some(StdioSlot::Buffered(buf)) => {
                    if buf.len() < 256 {
                        buf.push(StdioEvent::Stderr(data));
                    }
                }
                None => {
                    map.insert(proc_id, StdioSlot::Buffered(vec![StdioEvent::Stderr(data)]));
                }
            }
        }
        AgentFrame::StdioExited { proc_id, exit_code } => {
            let mut map = stdios.lock().await;
            match map.remove(&proc_id) {
                Some(StdioSlot::Active(tx)) => {
                    let _ = tx.send(StdioEvent::Exited(exit_code));
                }
                Some(StdioSlot::Buffered(mut buf)) => {
                    buf.push(StdioEvent::Exited(exit_code));
                    map.insert(proc_id, StdioSlot::Buffered(buf));
                }
                None => {
                    map.insert(
                        proc_id,
                        StdioSlot::Buffered(vec![StdioEvent::Exited(exit_code)]),
                    );
                }
            }
        }
    }
}

async fn fail_all_pending(pending: &PendingMap, ptys: &PtyMap, stdios: &StdioMap) {
    for (_, tx) in pending.lock().await.drain() {
        let _ = tx.send(Err("remote tunnel disconnected".to_string()));
    }
    for (_, slot) in ptys.lock().await.drain() {
        if let PtySlot::Active(tx) = slot {
            let _ = tx.send(PtyEvent::Exited(None));
        }
    }
    for (_, slot) in stdios.lock().await.drain() {
        if let StdioSlot::Active(tx) = slot {
            let _ = tx.send(StdioEvent::Exited(None));
        }
    }
}

impl RelayBackend {
    pub async fn connect(
        relay_url: &str,
        token: &str,
        machine: &MachineInfo,
        override_root: Option<&str>,
    ) -> Result<Self> {
        Self::connect_with_p2p(relay_url, token, machine, override_root, true).await
    }

    pub async fn connect_with_p2p(
        relay_url: &str,
        token: &str,
        machine: &MachineInfo,
        override_root: Option<&str>,
        enable_p2p: bool,
    ) -> Result<Self> {
        ensure_rustls_ring();
        let ws_base = normalize_relay_ws_url(relay_url);
        let encoded_id = percent_encode_query_value(&machine.id);
        let ws_url = format!("{ws_base}/ws/client?machine={encoded_id}");

        let mut req = ws_url
            .as_str()
            .into_client_request()
            .with_context(|| format!("invalid relay WebSocket URL `{ws_url}`"))?;
        let auth_val = format!("Bearer {token}")
            .parse()
            .context("invalid characters in relay token")?;
        req.headers_mut().insert("Authorization", auth_val);

        let (ws_stream, _) = tokio::time::timeout(
            Duration::from_secs(15),
            connect_async_with_config(req, None, true),
        )
        .await
        .map_err(|_| anyhow!("timed out connecting to relay `{ws_url}`"))?
        .with_context(|| format!("failed to connect to relay `{ws_url}`"))?;
        let (mut ws_tx, mut ws_rx) = ws_stream.split();

        // 0. Receive initial ClientTunnelSetup (session_id + optional UDP rendezvous port)
        let setup: ClientTunnelSetup = tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                match ws_rx.next().await {
                    Some(Ok(Message::Text(txt))) => {
                        return serde_json::from_str::<ClientTunnelSetup>(&txt)
                            .context("invalid ClientTunnelSetup JSON from relay");
                    }
                    Some(Ok(Message::Ping(p))) => {
                        let _ = ws_tx.send(Message::Pong(p)).await;
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let reason = frame
                            .map(|f| f.reason.to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "tunnel closed by relay".to_string());
                        return Err(anyhow!(reason));
                    }
                    Some(Err(e)) => return Err(anyhow!("relay tunnel error: {e}")),
                    None => return Err(anyhow!("relay closed before tunnel setup")),
                    _ => {}
                }
            }
        })
        .await
        .map_err(|_| anyhow!("timed out waiting for relay tunnel setup"))??;

        // 1. E2EE X25519 + PSK Handshake directly with cloud PC's yare-agent
        let (client_hs, client_hello) =
            ClientHandshake::start(token).context("failed to start E2EE handshake")?;
        ws_tx
            .send(Message::Binary(client_hello.into()))
            .await
            .context("failed to send E2EE ClientHello")?;

        let agent_hello = tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                match ws_rx.next().await {
                    Some(Ok(Message::Binary(data))) => return Ok(data.to_vec()),
                    Some(Ok(Message::Ping(p))) => {
                        let _ = ws_tx.send(Message::Pong(p)).await;
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let reason = frame
                            .map(|f| f.reason.to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "tunnel closed by relay".to_string());
                        return Err(anyhow!(reason));
                    }
                    Some(Err(e)) => return Err(anyhow!("relay tunnel error: {e}")),
                    None => return Err(anyhow!("relay tunnel closed before handshake completed")),
                    _ => {}
                }
            }
        })
        .await
        .map_err(|_| anyhow!("timed out waiting for cloud computer handshake"))??;

        let e2e = client_hs
            .finish(token, &agent_hello)
            .context("E2EE handshake verification failed")?;
        let (mut e2e_tx, mut e2e_rx) = e2e.split();

        let parsed_host = parse_http_url(&normalize_relay_http_url(relay_url))
            .map(|p| (p.host, p.port))
            .unwrap_or_else(|_| (relay_url.to_string(), 80));

        // 2. P2P Candidate Discovery + NAT Classification + E2EE Offer Exchange
        let client_nonce = random_nonce_16()?;
        let (udp_sock_opt, candidates, my_nat) = if enable_p2p {
            let (relay_udp_addrs, is_loopback) =
                resolve_relay_udp_addrs(&parsed_host.0, &setup.udp_rendezvous_ports).await;
            match bind_and_discover_candidates(token, &relay_udp_addrs, !is_loopback, is_loopback)
                .await
            {
                Ok(disc) => (Some(disc.socket), disc.candidates, disc.nat_type),
                Err(_) => (None, Vec::new(), NatType::Unknown),
            }
        } else {
            (None, Vec::new(), NatType::Unknown)
        };

        let client_offer = P2pOffer {
            nonce: client_nonce,
            candidates: candidates.clone(),
            nat_type: my_nat,
            agent_cert_sha256: None,
        };
        send_e2e_ws_frame(&mut ws_tx, &mut e2e_tx, &client_offer).await?;

        let agent_offer_bytes = tokio::time::timeout(
            Duration::from_secs(10),
            recv_e2e_ws_binary(&mut ws_rx, &mut e2e_rx),
        )
        .await
        .map_err(|_| anyhow!("timed out waiting for agent P2P offer"))??;
        let agent_offer: P2pOffer =
            decode_frame(&agent_offer_bytes).context("invalid agent P2P offer")?;

        tracing::info!(
            "P2P offers for `{}`: client_nat={my_nat:?} client_cands={candidates:?} | agent_nat={:?} agent_cands={:?}",
            machine.name,
            agent_offer.nat_type,
            agent_offer.candidates
        );

        // 3. Attempt Simultaneous UDP Hole Punch + Direct Pinned QUIC (fallback to E2EE WS seamlessly)
        let direct_quic = if enable_p2p
            && let (Some(udp_sock), Some(agent_cert_sha256)) =
                (udp_sock_opt, agent_offer.agent_cert_sha256)
            && !agent_offer.candidates.is_empty()
        {
            let punch_token = derive_punch_token(&client_nonce, &agent_offer.nonce);
            let peer_nat = agent_offer.nat_type;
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
                    &agent_offer.candidates,
                    my_nat,
                    peer_nat,
                    PeerRole::Client,
                    &punch_token,
                    punch_timeout,
                )
                .await?
                else {
                    return Err(anyhow!("UDP hole punch timed out"));
                };
                // Brief pause so agent transitions its bound UDP socket into QUIC server mode
                tokio::time::sleep(Duration::from_millis(25)).await;

                let client_cfg = build_quic_client_config(agent_cert_sha256)?;
                let mut endpoint = create_quic_endpoint(punched_sock, None)?;
                endpoint.set_default_client_config(client_cfg);

                let connecting = endpoint
                    .connect(peer_addr, "yare-agent")
                    .context("failed to initiate QUIC connection")?;
                let conn = tokio::time::timeout(Duration::from_secs(3), connecting)
                    .await
                    .map_err(|_| anyhow!("QUIC handshake timed out"))??;

                // Open dedicated Stream 0 (interactive PTY) + Stream 1 (RPC / LSP stdio)
                let (mut pty_tx, pty_rx) = conn.open_bi().await?;
                pty_tx.write_all(&[STREAM_KIND_PTY]).await?;

                let (mut rpc_tx, mut rpc_rx) = conn.open_bi().await?;
                rpc_tx.write_all(&[STREAM_KIND_RPC]).await?;

                // Wait for agent's 1-byte stream ack proving both streams are wired
                let mut ack = [0u8; 1];
                tokio::time::timeout(Duration::from_secs(3), rpc_rx.read_exact(&mut ack))
                    .await
                    .map_err(|_| anyhow!("timed out waiting for QUIC stream ack"))??;

                Ok::<DirectClientQuic, anyhow::Error>(DirectClientQuic {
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
                        Ok(quic) => {
                            let _ = send_e2e_ws_frame(&mut ws_tx, &mut e2e_tx, &P2pSignal::UseDirect).await;
                            let _ = ws_tx.send(Message::Close(None)).await;
                            tracing::info!(
                                "connected to `{}` via Direct P2P QUIC (session={})",
                                machine.name,
                                setup.session_id
                            );
                            Some(quic)
                        }
                        Err(err) => {
                            tracing::info!(
                                "P2P direct failed for `{}` ({err:#}); seamlessly using E2EE WS relay",
                                machine.name
                            );
                            let _ = send_e2e_ws_frame(&mut ws_tx, &mut e2e_tx, &P2pSignal::UseRelay).await;
                            let _ = tokio::time::timeout(
                                Duration::from_secs(5),
                                recv_e2e_ws_binary(&mut ws_rx, &mut e2e_rx),
                            ).await?;
                            None
                        }
                    }
                }
                ws_sig = recv_e2e_ws_binary(&mut ws_rx, &mut e2e_rx) => {
                    let _ = ws_sig?;
                    // Agent signaled early fallback; echo UseRelay and stay on WS immediately
                    let _ = send_e2e_ws_frame(&mut ws_tx, &mut e2e_tx, &P2pSignal::UseRelay).await;
                    None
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

        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<ClientFrame>();
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let ptys: PtyMap = Arc::new(Mutex::new(HashMap::new()));
        let stdios: StdioMap = Arc::new(Mutex::new(HashMap::new()));

        let is_direct_p2p = direct_quic.is_some();

        if let Some(quic) = direct_quic {
            let DirectClientQuic {
                _endpoint,
                _conn,
                mut pty_tx,
                mut pty_rx,
                mut rpc_tx,
                mut rpc_rx,
            } = quic;

            let (pty_out_tx, mut pty_out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
            let (rpc_out_tx, mut rpc_out_rx) = mpsc::unbounded_channel::<Vec<u8>>();

            let writer_tx = out_tx.clone();
            tokio::spawn(async move {
                let mut ping_interval = tokio::time::interval(Duration::from_secs(20));
                ping_interval.tick().await;
                loop {
                    tokio::select! {
                        frame = out_rx.recv() => {
                            let Some(frame) = frame else { break };
                            let is_pty = matches!(
                                frame,
                                ClientFrame::PtyInput { .. }
                                    | ClientFrame::PtyResize { .. }
                                    | ClientFrame::PtyClose { .. }
                            );
                            let Ok(bytes) = encode_frame(&frame) else { continue };
                            if is_pty {
                                if pty_out_tx.send(bytes).is_err() { break; }
                            } else if rpc_out_tx.send(bytes).is_err() {
                                break;
                            }
                        }
                        _ = ping_interval.tick() => {
                            let _ = writer_tx.send(ClientFrame::Ping);
                        }
                    }
                }
            });

            tokio::spawn(async move {
                while let Some(bytes) = pty_out_rx.recv().await {
                    if write_quic_frame(&mut pty_tx, &bytes).await.is_err() {
                        break;
                    }
                }
                let _ = pty_tx.finish();
            });

            tokio::spawn(async move {
                while let Some(bytes) = rpc_out_rx.recv().await {
                    if write_quic_frame(&mut rpc_tx, &bytes).await.is_err() {
                        break;
                    }
                }
                let _ = rpc_tx.finish();
            });

            let pending_r = Arc::clone(&pending);
            let ptys_r = Arc::clone(&ptys);
            let stdios_r = Arc::clone(&stdios);
            tokio::spawn(async move {
                let pty_reader = {
                    let pending = Arc::clone(&pending_r);
                    let ptys = Arc::clone(&ptys_r);
                    let stdios = Arc::clone(&stdios_r);
                    async move {
                        while let Ok(Some(bytes)) = read_quic_frame(&mut pty_rx).await {
                            if let Ok(frame) = decode_frame::<AgentFrame>(&bytes) {
                                dispatch_agent_frame(frame, &pending, &ptys, &stdios).await;
                            } else {
                                break;
                            }
                        }
                    }
                };
                let rpc_reader = {
                    let pending = Arc::clone(&pending_r);
                    let ptys = Arc::clone(&ptys_r);
                    let stdios = Arc::clone(&stdios_r);
                    async move {
                        while let Ok(Some(bytes)) = read_quic_frame(&mut rpc_rx).await {
                            if let Ok(frame) = decode_frame::<AgentFrame>(&bytes) {
                                dispatch_agent_frame(frame, &pending, &ptys, &stdios).await;
                            } else {
                                break;
                            }
                        }
                    }
                };
                tokio::select! {
                    _ = pty_reader => {}
                    _ = rpc_reader => {}
                }
                _conn.close(0u32.into(), b"client closed");
                drop(_endpoint);
                fail_all_pending(&pending_r, &ptys_r, &stdios_r).await;
            });
        } else {
            let writer_tx = out_tx.clone();
            tokio::spawn(async move {
                let mut ping_interval = tokio::time::interval(Duration::from_secs(25));
                ping_interval.tick().await;
                loop {
                    tokio::select! {
                        frame = out_rx.recv() => {
                            let Some(frame) = frame else { break };
                            let Ok(plain) = encode_frame(&frame) else { continue };
                            let Ok(ct) = e2e_tx.encrypt(&plain) else { break };
                            if ws_tx.send(Message::Binary(ct.into())).await.is_err() {
                                break;
                            }
                        }
                        _ = ping_interval.tick() => {
                            let _ = writer_tx.send(ClientFrame::Ping);
                        }
                    }
                }
                let _ = ws_tx.send(Message::Close(None)).await;
            });

            let pending_reader = Arc::clone(&pending);
            let ptys_reader = Arc::clone(&ptys);
            let stdios_reader = Arc::clone(&stdios);
            tokio::spawn(async move {
                while let Some(msg) = ws_rx.next().await {
                    match msg {
                        Ok(Message::Binary(ct)) => {
                            let Ok(plain) = e2e_rx.decrypt(&ct) else {
                                tracing::warn!("relay tunnel E2EE decrypt failed; closing session");
                                break;
                            };
                            let Ok(frame) = decode_frame::<AgentFrame>(&plain) else {
                                tracing::warn!("relay tunnel RPC decode failed; closing session");
                                break;
                            };
                            dispatch_agent_frame(
                                frame,
                                &pending_reader,
                                &ptys_reader,
                                &stdios_reader,
                            )
                            .await;
                        }
                        Ok(Message::Close(_)) | Err(_) => break,
                        _ => {}
                    }
                }
                fail_all_pending(&pending_reader, &ptys_reader, &stdios_reader).await;
            });
        }

        let root_dir = override_root
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| machine.default_root.clone());

        let label = if is_direct_p2p {
            format!("⚡ P2P: {}", machine.name)
        } else {
            format!("⇄ Relay: {}", machine.name)
        };

        let info = ConnectionInfo {
            label,
            host: parsed_host.0,
            port: parsed_host.1,
            username: format!("{}/{}", machine.os, machine.arch),
            root_dir,
        };

        Ok(Self {
            out_tx,
            pending,
            ptys,
            stdios,
            next_req_id: AtomicU64::new(1),
            info,
        })
    }

    async fn rpc(&self, request: RpcRequest) -> Result<RpcResponse> {
        let id = self.next_req_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);

        if self
            .out_tx
            .send(ClientFrame::Request { id, request })
            .is_err()
        {
            self.pending.lock().await.remove(&id);
            bail!("relay tunnel is closed");
        }

        let res = tokio::time::timeout(Duration::from_secs(30), rx)
            .await
            .map_err(|_| anyhow!("remote RPC timed out over relay tunnel"))?
            .map_err(|_| anyhow!("relay tunnel closed before reply"))?;
        res.map_err(|e| anyhow!(e))
    }
}

#[async_trait]
impl RemoteBackend for RelayBackend {
    async fn list_dir(&self, path: &str) -> Result<Vec<RemoteEntry>> {
        match self
            .rpc(RpcRequest::ListDir {
                path: path.to_string(),
            })
            .await?
        {
            RpcResponse::Entries(list) => Ok(list.into_iter().map(map_rpc_entry).collect()),
            other => bail!("unexpected RPC response for ListDir: {other:?}"),
        }
    }

    async fn stat(&self, path: &str) -> Result<RemoteEntry> {
        match self
            .rpc(RpcRequest::Stat {
                path: path.to_string(),
            })
            .await?
        {
            RpcResponse::Entry(entry) => Ok(map_rpc_entry(entry)),
            other => bail!("unexpected RPC response for Stat: {other:?}"),
        }
    }

    async fn read_file(&self, path: &str) -> Result<Vec<u8>> {
        match self
            .rpc(RpcRequest::ReadFile {
                path: path.to_string(),
            })
            .await?
        {
            RpcResponse::Bytes(bytes) => Ok(bytes),
            other => bail!("unexpected RPC response for ReadFile: {other:?}"),
        }
    }

    async fn write_file(&self, path: &str, data: &[u8]) -> Result<()> {
        match self
            .rpc(RpcRequest::WriteFile {
                path: path.to_string(),
                data: data.to_vec(),
            })
            .await?
        {
            RpcResponse::Ok => Ok(()),
            other => bail!("unexpected RPC response for WriteFile: {other:?}"),
        }
    }

    async fn create_file(&self, path: &str) -> Result<()> {
        match self
            .rpc(RpcRequest::CreateFile {
                path: path.to_string(),
            })
            .await?
        {
            RpcResponse::Ok => Ok(()),
            other => bail!("unexpected RPC response for CreateFile: {other:?}"),
        }
    }

    async fn create_dir(&self, path: &str) -> Result<()> {
        match self
            .rpc(RpcRequest::CreateDir {
                path: path.to_string(),
            })
            .await?
        {
            RpcResponse::Ok => Ok(()),
            other => bail!("unexpected RPC response for CreateDir: {other:?}"),
        }
    }

    async fn rename(&self, from: &str, to: &str) -> Result<()> {
        match self
            .rpc(RpcRequest::Rename {
                from: from.to_string(),
                to: to.to_string(),
            })
            .await?
        {
            RpcResponse::Ok => Ok(()),
            other => bail!("unexpected RPC response for Rename: {other:?}"),
        }
    }

    async fn remove_file(&self, path: &str) -> Result<()> {
        match self
            .rpc(RpcRequest::RemoveFile {
                path: path.to_string(),
            })
            .await?
        {
            RpcResponse::Ok => Ok(()),
            other => bail!("unexpected RPC response for RemoveFile: {other:?}"),
        }
    }

    async fn remove_dir(&self, path: &str) -> Result<()> {
        match self
            .rpc(RpcRequest::RemoveDir {
                path: path.to_string(),
            })
            .await?
        {
            RpcResponse::Ok => Ok(()),
            other => bail!("unexpected RPC response for RemoveDir: {other:?}"),
        }
    }

    async fn resolve_home_dir(&self) -> Result<String> {
        match self.rpc(RpcRequest::ResolveHomeDir).await? {
            RpcResponse::Path(p) => Ok(p),
            other => bail!("unexpected RPC response for ResolveHomeDir: {other:?}"),
        }
    }

    async fn open_pty(&self, cols: u32, rows: u32, cwd: Option<&str>) -> Result<PtySession> {
        let pty_id = match self
            .rpc(RpcRequest::OpenPty {
                cols,
                rows,
                cwd: cwd.map(String::from),
            })
            .await?
        {
            RpcResponse::PtyOpened { pty_id } => pty_id,
            other => bail!("unexpected RPC response for OpenPty: {other:?}"),
        };

        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        {
            let mut map = self.ptys.lock().await;
            let mut already_exited = false;
            if let Some(PtySlot::Buffered(early)) = map.remove(&pty_id) {
                for ev in early {
                    if matches!(ev, PtyEvent::Exited(_)) {
                        already_exited = true;
                    }
                    let _ = ev_tx.send(ev);
                }
            }
            if !already_exited {
                map.insert(pty_id, PtySlot::Active(ev_tx));
            }
        }

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<PtyCommand>();
        let out_tx = self.out_tx.clone();
        let ptys_map = Arc::clone(&self.ptys);
        tokio::spawn(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                let frame = match cmd {
                    PtyCommand::Input(data) => ClientFrame::PtyInput { pty_id, data },
                    PtyCommand::Resize { cols, rows } => {
                        ClientFrame::PtyResize { pty_id, cols, rows }
                    }
                    PtyCommand::Close => {
                        let _ = out_tx.send(ClientFrame::PtyClose { pty_id });
                        ptys_map.lock().await.remove(&pty_id);
                        break;
                    }
                };
                if out_tx.send(frame).is_err() {
                    break;
                }
            }
        });

        Ok(PtySession {
            writer: PtyWriter { tx: cmd_tx },
            events: ev_rx,
        })
    }

    async fn exec_command(&self, command: &str, cwd: Option<&str>) -> Result<ExecOutput> {
        match self
            .rpc(RpcRequest::ExecCommand {
                command: command.to_string(),
                cwd: cwd.map(String::from),
            })
            .await?
        {
            RpcResponse::ExecOutput {
                stdout,
                stderr,
                exit_status,
            } => Ok(ExecOutput {
                stdout,
                stderr,
                exit_status,
            }),
            other => bail!("unexpected RPC response for ExecCommand: {other:?}"),
        }
    }

    async fn spawn_stdio(&self, command: &str, cwd: Option<&str>) -> Result<StdioSession> {
        let proc_id = match self
            .rpc(RpcRequest::SpawnStdio {
                command: command.to_string(),
                cwd: cwd.map(String::from),
            })
            .await?
        {
            RpcResponse::StdioSpawned { proc_id } => proc_id,
            other => bail!("unexpected RPC response for SpawnStdio: {other:?}"),
        };

        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        {
            let mut map = self.stdios.lock().await;
            let mut already_exited = false;
            if let Some(StdioSlot::Buffered(early)) = map.remove(&proc_id) {
                for ev in early {
                    if matches!(ev, StdioEvent::Exited(_)) {
                        already_exited = true;
                    }
                    let _ = ev_tx.send(ev);
                }
            }
            if !already_exited {
                map.insert(proc_id, StdioSlot::Active(ev_tx));
            }
        }

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<StdioCommand>();
        let out_tx = self.out_tx.clone();
        let stdios_map = Arc::clone(&self.stdios);
        tokio::spawn(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                let frame = match cmd {
                    StdioCommand::Input(data) => ClientFrame::StdioInput { proc_id, data },
                    StdioCommand::Close => {
                        let _ = out_tx.send(ClientFrame::StdioClose { proc_id });
                        stdios_map.lock().await.remove(&proc_id);
                        break;
                    }
                };
                if out_tx.send(frame).is_err() {
                    break;
                }
            }
        });

        Ok(StdioSession {
            writer: StdioWriter { tx: cmd_tx },
            events: ev_rx,
        })
    }

    fn connection_info(&self) -> ConnectionInfo {
        self.info.clone()
    }

    async fn disconnect(&self) -> Result<()> {
        for &pty_id in self.ptys.lock().await.keys() {
            let _ = self.out_tx.send(ClientFrame::PtyClose { pty_id });
        }
        for &proc_id in self.stdios.lock().await.keys() {
            let _ = self.out_tx.send(ClientFrame::StdioClose { proc_id });
        }
        Ok(())
    }
}
