pub mod routes;
pub mod state;

use std::net::SocketAddr;

use anyhow::{Context, Result};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;
use yare_protocol::handle_relay_udp_probe;

pub use routes::build_router;
pub use state::RelayState;

/// Spawns a single authenticated UDP rendezvous listener replying with the sender's observed
/// external `SocketAddr`. Binding two ports (e.g. 7444 & 7445) lets peers classify Cone vs
/// Symmetric NAT in a single RTT.
pub async fn spawn_udp_rendezvous(
    bind_addr: SocketAddr,
    token: String,
) -> Result<(u16, JoinHandle<()>)> {
    let socket = UdpSocket::bind(bind_addr)
        .await
        .with_context(|| format!("failed to bind UDP rendezvous socket on {bind_addr}"))?;
    let bound_port = socket.local_addr()?.port();

    let handle = tokio::spawn(async move {
        let mut buf = [0u8; 256];
        loop {
            match socket.recv_from(&mut buf).await {
                Ok((n, from)) => {
                    if let Some(ack) = handle_relay_udp_probe(&token, &buf[..n], from) {
                        let _ = socket.send_to(&ack, from).await;
                    }
                }
                Err(err) => {
                    tracing::debug!("UDP rendezvous recv error: {err}");
                }
            }
        }
    });

    Ok((bound_port, handle))
}

/// Spawns primary + secondary UDP rendezvous listeners (e.g. `port` and `port + 1`, or two
/// ephemeral ports when `bind_addr.port() == 0`) for NAT-type classification & P2P discovery.
pub async fn spawn_dual_udp_rendezvous(
    primary_bind: SocketAddr,
    token: String,
) -> Result<(Vec<u16>, Vec<JoinHandle<()>>)> {
    let (p1, h1) = spawn_udp_rendezvous(primary_bind, token.clone()).await?;
    let mut ports = vec![p1];
    let mut handles = vec![h1];

    let secondary_port = if primary_bind.port() == 0 {
        0
    } else {
        primary_bind.port().saturating_add(1)
    };
    let secondary_bind = SocketAddr::new(primary_bind.ip(), secondary_port);
    match spawn_udp_rendezvous(secondary_bind, token).await {
        Ok((p2, h2)) => {
            ports.push(p2);
            handles.push(h2);
        }
        Err(err) => {
            tracing::warn!(
                "secondary UDP rendezvous bind on {secondary_bind} failed ({err:#}); continuing with primary port {p1}"
            );
        }
    }

    Ok((ports, handles))
}
