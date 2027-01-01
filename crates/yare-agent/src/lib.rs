pub mod fs_ops;
pub mod pty_ops;
pub mod tunnel;

use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::watch;
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use yare_protocol::{AgentControlMsg, RelayControlMsg};

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub relay_url: String,
    pub token: String,
    pub name: String,
    pub default_root: String,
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

/// Runs the outbound agent control loop with automatic exponential backoff reconnection.
pub async fn run_agent_until_shutdown(
    cfg: AgentConfig,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<()> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let relay_ws = normalize_relay_ws_url(&cfg.relay_url);
    let mut backoff_secs = 1u64;

    loop {
        if *shutdown_rx.borrow() {
            return Ok(());
        }
        match run_control_once(&relay_ws, &cfg, &mut shutdown_rx).await {
            Ok(()) => {
                if *shutdown_rx.borrow() {
                    return Ok(());
                }
                tracing::warn!("relay control connection closed; reconnecting in 1s...");
                backoff_secs = 1;
            }
            Err(err) => {
                tracing::warn!("relay control error: {err:#}; retrying in {backoff_secs}s...");
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    return Ok(());
                }
            }
        }
        backoff_secs = (backoff_secs * 2).min(15);
    }
}

async fn run_control_once(
    relay_ws: &str,
    cfg: &AgentConfig,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<()> {
    let url = format!("{relay_ws}/ws/agent");
    let req = tunnel::build_ws_request(&url, &cfg.token)?;
    let (ws_stream, _) = connect_async_with_config(req, None, true)
        .await
        .with_context(|| format!("failed to connect control WS to `{url}`"))?;
    let (mut ws_tx, mut ws_rx) = ws_stream.split();

    let hostname = gethostname::gethostname().to_string_lossy().into_owned();
    let reg = AgentControlMsg::Register {
        name: cfg.name.clone(),
        hostname,
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        default_root: cfg.default_root.clone(),
    };
    ws_tx
        .send(Message::Text(serde_json::to_string(&reg)?.into()))
        .await
        .context("failed to send Register message")?;

    let mut hb = tokio::time::interval(Duration::from_secs(20));
    hb.tick().await;

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    let _ = ws_tx.send(Message::Close(None)).await;
                    return Ok(());
                }
            }
            _ = hb.tick() => {
                let hb_msg = serde_json::to_string(&AgentControlMsg::Heartbeat)?;
                if ws_tx.send(Message::Text(hb_msg.into())).await.is_err() {
                    return Ok(());
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Text(txt))) => {
                        match serde_json::from_str::<RelayControlMsg>(&txt) {
                            Ok(RelayControlMsg::Registered { machine }) => {
                                tracing::info!(
                                    "registered online as `{}` (root={}) via {relay_ws}",
                                    machine.id,
                                    machine.default_root
                                );
                            }
                            Ok(RelayControlMsg::OpenTunnel {
                                session_id,
                                udp_rendezvous_ports,
                            }) => {
                                let relay_ws = relay_ws.to_string();
                                let token = cfg.token.clone();
                                let default_root = cfg.default_root.clone();
                                tokio::spawn(async move {
                                    tracing::info!("opening E2EE/P2P tunnel session={session_id}");
                                    if let Err(err) = tunnel::handle_tunnel(
                                        relay_ws,
                                        token,
                                        session_id.clone(),
                                        udp_rendezvous_ports,
                                        default_root,
                                    ).await {
                                        tracing::warn!("tunnel session={session_id} ended with error: {err:#}");
                                    }
                                });
                            }
                            Ok(RelayControlMsg::Error { message }) => {
                                tracing::error!("relay error: {message}");
                            }
                            Err(err) => {
                                tracing::debug!("unrecognized relay control text: {err}");
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if ws_tx.send(Message::Pong(payload)).await.is_err() {
                            return Ok(());
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => return Ok(()),
                    Some(Err(err)) => return Err(err.into()),
                    _ => {}
                }
            }
        }
    }
}
