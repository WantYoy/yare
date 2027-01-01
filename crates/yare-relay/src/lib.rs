pub mod routes;
pub mod state;

use std::net::SocketAddr;

use anyhow::{Context, Result};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;
use yare_protocol::handle_relay_udp_probe;

pub use routes::build_router;
pub use state::RelayState;

/// Spawns the lightweight authenticated UDP rendezvous server used by `yare` and `yare-agent`
/// to discover their NAT-mapped external UDP addresses for P2P QUIC hole punching.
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
