use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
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
    AgentFrame, ClientFrame, ClientHandshake, ClientTunnelSetup, MachineInfo, NatType, P2pOffer,
    PeerRole, RpcEntryKind, RpcRemoteEntry, RpcRequest, RpcResponse, STREAM_KIND_PTY,
    STREAM_KIND_RPC, bind_and_discover_candidates, build_quic_client_config, create_quic_endpoint,
    decode_frame, derive_punch_token, encode_frame, punch_udp_hole, random_nonce_16,
    read_quic_frame, write_quic_frame,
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

/// Priority dual-queue outbound sender: interactive PTY (`hi`) always preempts bulk RPC/Stdio (`lo`).
#[derive(Clone)]
struct ClientOutTx {
    hi: mpsc::UnboundedSender<ClientFrame>,
    lo: mpsc::UnboundedSender<ClientFrame>,
}

/// End-to-End Encrypted Relay + Live Background Direct P2P QUIC backend.
///
/// Connects instantly over E2EE WebSocket (zero P2P wait!), prioritizes interactive PTY frames
/// ahead of bulk file/LSP frames, and upgrades seamlessly in the background to Direct P2P QUIC
/// whenever NAT traversal succeeds.
pub struct RelayBackend {
    out_tx: ClientOutTx,
    pending: PendingMap,
    ptys: PtyMap,
    stdios: StdioMap,
    next_req_id: AtomicU64,
    info: Arc<RwLock<ConnectionInfo>>,
    p2p_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

struct DirectClientQuicWriters {
    pty_tx: quinn::SendStream,
    rpc_tx: quinn::SendStream,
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
        AgentFrame::Pong | AgentFrame::P2pOffer(_) | AgentFrame::SwitchToDirect => {}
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

        // 2. Immediately bring up Priority Dual-Queue E2EE WS transport (ZERO P2P startup delay!)
        let (hi_tx, mut hi_rx) = mpsc::unbounded_channel::<ClientFrame>();
        let (lo_tx, mut lo_rx) = mpsc::unbounded_channel::<ClientFrame>();
        let out_tx = ClientOutTx {
            hi: hi_tx,
            lo: lo_tx,
        };
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let ptys: PtyMap = Arc::new(Mutex::new(HashMap::new()));
        let stdios: StdioMap = Arc::new(Mutex::new(HashMap::new()));

        let root_dir = override_root
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| machine.default_root.clone());

        let info = Arc::new(RwLock::new(ConnectionInfo {
            label: format!("⇄ Relay: {}", machine.name),
            host: parsed_host.0.clone(),
            port: parsed_host.1,
            username: format!("{}/{}", machine.os, machine.arch),
            root_dir,
            remote_os: Some(machine.os.clone()),
            remote_arch: Some(machine.arch.clone()),
        }));

        let (writer_upgrade_tx, writer_upgrade_rx) = oneshot::channel::<DirectClientQuicWriters>();
        let (agent_offer_tx, agent_offer_rx) = oneshot::channel::<P2pOffer>();
        let agent_offer_slot = Arc::new(Mutex::new(Some(agent_offer_tx)));
        let upgraded_to_quic = Arc::new(AtomicBool::new(false));

        // Writer task: biased priority (PTY hi_rx always beats bulk lo_rx) + seamless WS->QUIC cutover
        tokio::spawn(async move {
            let mut ping_interval = tokio::time::interval(Duration::from_secs(25));
            ping_interval.tick().await;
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
                            if let Ok(plain) = encode_frame(&ClientFrame::SwitchToDirect)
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
                    frame = lo_rx.recv() => {
                        let Some(frame) = frame else { break None };
                        let Ok(plain) = encode_frame(&frame) else { continue };
                        let Ok(ct) = e2e_tx.encrypt(&plain) else { break None };
                        if ws_tx.send(Message::Binary(ct.into())).await.is_err() {
                            break None;
                        }
                    }
                    _ = ping_interval.tick() => {
                        if let Ok(plain) = encode_frame(&ClientFrame::Ping)
                            && let Ok(ct) = e2e_tx.encrypt(&plain)
                            && ws_tx.send(Message::Binary(ct.into())).await.is_err()
                        {
                            break None;
                        }
                    }
                }
            };

            if let Some(DirectClientQuicWriters {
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
                    while let Some(frame) = lo_rx.recv().await {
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

        // WS reader task: dispatches frames immediately; exits cleanly without failing session if
        // background P2P upgrades the session to Direct QUIC!
        {
            let pending_reader = Arc::clone(&pending);
            let ptys_reader = Arc::clone(&ptys);
            let stdios_reader = Arc::clone(&stdios);
            let offer_slot = Arc::clone(&agent_offer_slot);
            let upgraded_flag = Arc::clone(&upgraded_to_quic);
            tokio::spawn(async move {
                let mut saw_switch = false;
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
                            match frame {
                                AgentFrame::P2pOffer(offer) => {
                                    if let Some(tx) = offer_slot.lock().await.take() {
                                        let _ = tx.send(offer);
                                    }
                                }
                                AgentFrame::SwitchToDirect => {
                                    saw_switch = true;
                                    break;
                                }
                                other => {
                                    dispatch_agent_frame(
                                        other,
                                        &pending_reader,
                                        &ptys_reader,
                                        &stdios_reader,
                                    )
                                    .await;
                                }
                            }
                        }
                        Ok(Message::Close(_)) | Err(_) => break,
                        _ => {}
                    }
                }
                if !saw_switch && !upgraded_flag.load(Ordering::Acquire) {
                    fail_all_pending(&pending_reader, &ptys_reader, &stdios_reader).await;
                }
            });
        }

        // 3. Background Non-Blocking P2P Direct QUIC Upgrade (upgrades live session seamlessly!)
        let p2p_task = if enable_p2p {
            let token_p2p = token.to_string();
            let host_p2p = parsed_host.0.clone();
            let ports_p2p = setup.udp_rendezvous_ports.clone();
            let session_id = setup.session_id.clone();
            let machine_name = machine.name.clone();
            let out_hi = out_tx.hi.clone();
            let pending_q = Arc::clone(&pending);
            let ptys_q = Arc::clone(&ptys);
            let stdios_q = Arc::clone(&stdios);
            let info_q = Arc::clone(&info);
            let upgraded_flag = Arc::clone(&upgraded_to_quic);

            Some(tokio::spawn(async move {
                let (relay_udp_addrs, is_loopback) =
                    resolve_relay_udp_addrs(&host_p2p, &ports_p2p).await;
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
                let Ok(client_nonce) = random_nonce_16() else {
                    return;
                };
                let client_offer = P2pOffer {
                    nonce: client_nonce,
                    candidates: disc.candidates.clone(),
                    nat_type: disc.nat_type,
                    agent_cert_sha256: None,
                };
                if out_hi.send(ClientFrame::P2pOffer(client_offer)).is_err() {
                    return;
                }
                drop(out_hi);

                let Ok(Ok(agent_offer)) =
                    tokio::time::timeout(Duration::from_secs(6), agent_offer_rx).await
                else {
                    return;
                };
                let Some(agent_cert_sha256) = agent_offer.agent_cert_sha256 else {
                    return;
                };
                if agent_offer.candidates.is_empty() {
                    return;
                }

                tracing::info!(
                    "background P2P offers for `{machine_name}`: client_nat={:?} client_cands={:?} | agent_nat={:?} agent_cands={:?}",
                    disc.nat_type,
                    disc.candidates,
                    agent_offer.nat_type,
                    agent_offer.candidates
                );

                let punch_token = derive_punch_token(&client_nonce, &agent_offer.nonce);
                let punch_timeout = if matches!(disc.nat_type, NatType::Symmetric { .. })
                    != matches!(agent_offer.nat_type, NatType::Symmetric { .. })
                {
                    Duration::from_millis(3200)
                } else {
                    Duration::from_millis(2000)
                };

                let Ok(Some((punched_sock, peer_addr))) = punch_udp_hole(
                    disc.socket,
                    &agent_offer.candidates,
                    disc.nat_type,
                    agent_offer.nat_type,
                    PeerRole::Client,
                    &punch_token,
                    punch_timeout,
                )
                .await
                else {
                    tracing::info!(
                        "background P2P unavailable for `{machine_name}`; staying on priority E2EE WS relay"
                    );
                    return;
                };

                // Brief pause so agent transitions its bound UDP socket into QUIC server mode
                tokio::time::sleep(Duration::from_millis(25)).await;

                let Ok(client_cfg) = build_quic_client_config(agent_cert_sha256) else {
                    return;
                };
                let Ok(mut endpoint) = create_quic_endpoint(punched_sock, None) else {
                    return;
                };
                endpoint.set_default_client_config(client_cfg);

                let Ok(connecting) = endpoint.connect(peer_addr, "yare-agent") else {
                    return;
                };
                let Ok(Ok(conn)) = tokio::time::timeout(Duration::from_secs(3), connecting).await
                else {
                    return;
                };

                let Ok((mut pty_tx, mut pty_rx)) = conn.open_bi().await else {
                    return;
                };
                if pty_tx.write_all(&[STREAM_KIND_PTY]).await.is_err() {
                    return;
                }
                let Ok((mut rpc_tx, mut rpc_rx)) = conn.open_bi().await else {
                    return;
                };
                if rpc_tx.write_all(&[STREAM_KIND_RPC]).await.is_err() {
                    return;
                }

                // Wait for agent's 1-byte ack proving both QUIC streams are live
                let mut ack = [0u8; 1];
                if tokio::time::timeout(Duration::from_secs(3), rpc_rx.read_exact(&mut ack))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .is_none()
                {
                    return;
                }

                // Mark upgraded & spawn QUIC readers BEFORE flipping writer to QUIC!
                upgraded_flag.store(true, Ordering::Release);
                if let Ok(mut guard) = info_q.write() {
                    guard.label = format!("⚡ P2P: {machine_name}");
                }
                tracing::info!(
                    "seamlessly upgraded `{machine_name}` to Direct P2P QUIC (session={session_id})"
                );

                tokio::spawn(async move {
                    let pty_reader = {
                        let pending = Arc::clone(&pending_q);
                        let ptys = Arc::clone(&ptys_q);
                        let stdios = Arc::clone(&stdios_q);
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
                        let pending = Arc::clone(&pending_q);
                        let ptys = Arc::clone(&ptys_q);
                        let stdios = Arc::clone(&stdios_q);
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
                    conn.close(0u32.into(), b"client closed");
                    drop(endpoint);
                    fail_all_pending(&pending_q, &ptys_q, &stdios_q).await;
                });

                let _ = writer_upgrade_tx.send(DirectClientQuicWriters { pty_tx, rpc_tx });
            }))
        } else {
            None
        };

        Ok(Self {
            out_tx,
            pending,
            ptys,
            stdios,
            next_req_id: AtomicU64::new(1),
            info,
            p2p_task: Mutex::new(p2p_task),
        })
    }

    async fn rpc(&self, request: RpcRequest) -> Result<RpcResponse> {
        let id = self.next_req_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);

        if self
            .out_tx
            .lo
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
        // Interactive PTY frames always go on the HIGH-PRIORITY channel!
        let out_hi = self.out_tx.hi.clone();
        let ptys_map = Arc::clone(&self.ptys);
        tokio::spawn(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                let frame = match cmd {
                    PtyCommand::Input(data) => ClientFrame::PtyInput { pty_id, data },
                    PtyCommand::Resize { cols, rows } => {
                        ClientFrame::PtyResize { pty_id, cols, rows }
                    }
                    PtyCommand::Close => {
                        let _ = out_hi.send(ClientFrame::PtyClose { pty_id });
                        ptys_map.lock().await.remove(&pty_id);
                        break;
                    }
                };
                if out_hi.send(frame).is_err() {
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
        // Bulk LSP Stdio traffic goes on the normal-priority channel so PTY never stalls
        let out_lo = self.out_tx.lo.clone();
        let stdios_map = Arc::clone(&self.stdios);
        tokio::spawn(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                let frame = match cmd {
                    StdioCommand::Input(data) => ClientFrame::StdioInput { proc_id, data },
                    StdioCommand::Close => {
                        let _ = out_lo.send(ClientFrame::StdioClose { proc_id });
                        stdios_map.lock().await.remove(&proc_id);
                        break;
                    }
                };
                if out_lo.send(frame).is_err() {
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
        self.info.read().expect("connection_info lock poisoned").clone()
    }

    async fn disconnect(&self) -> Result<()> {
        if let Some(handle) = self.p2p_task.lock().await.take() {
            handle.abort();
        }
        for &pty_id in self.ptys.lock().await.keys() {
            let _ = self.out_tx.hi.send(ClientFrame::PtyClose { pty_id });
        }
        for &proc_id in self.stdios.lock().await.keys() {
            let _ = self.out_tx.lo.send(ClientFrame::StdioClose { proc_id });
        }
        Ok(())
    }
}

impl Drop for RelayBackend {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.p2p_task.try_lock()
            && let Some(handle) = guard.take()
        {
            handle.abort();
        }
    }
}
