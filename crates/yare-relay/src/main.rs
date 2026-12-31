use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use tokio::net::TcpListener;
use yare_relay::{RelayState, build_router};

#[derive(Parser, Debug)]
#[command(name = "yare-relay", version, about = "yare WebSocket relay server for NAT cloud computers")]
struct Args {
    /// Listen address (bind to 127.0.0.1:7443 when behind Nginx)
    #[arg(long, env = "YARE_RELAY_LISTEN", default_value = "127.0.0.1:7443")]
    listen: SocketAddr,

    /// Shared secret token authenticating agents and yare clients
    #[arg(long, env = "YARE_RELAY_TOKEN")]
    token: String,

    /// Optional directory containing prebuilt `yare-agent-*` binaries served at /bin/<filename>
    #[arg(long, env = "YARE_RELAY_BIN_DIR")]
    bin_dir: Option<PathBuf>,

    /// Public base HTTP URL used inside /install.sh (e.g. http://47.120.50.190/yare-relay)
    #[arg(long, env = "YARE_RELAY_PUBLIC_URL")]
    public_url: Option<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    if args.token.trim().len() < 12 {
        anyhow::bail!("YARE_RELAY_TOKEN must be at least 12 characters long");
    }

    let state = RelayState::new(args.token, args.bin_dir, args.public_url);
    let app = build_router(state);

    let listener = TcpListener::bind(args.listen)
        .await
        .with_context(|| format!("failed to bind relay listener on {}", args.listen))?;
    tracing::info!("yare-relay listening on {}", args.listen);

    axum::serve(listener, app)
        .await
        .context("relay HTTP/WS server exited unexpectedly")?;
    Ok(())
}
