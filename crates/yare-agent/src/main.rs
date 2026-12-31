use anyhow::Result;
use clap::Parser;
use tokio::sync::watch;
use yare_agent::{AgentConfig, fs_ops, run_agent_until_shutdown};

#[derive(Parser, Debug)]
#[command(
    name = "yare-agent",
    version,
    about = "Outbound agent exposing a NAT / no-public-IP cloud computer to yare via yare-relay"
)]
struct Args {
    /// Relay server URL (e.g. ws://47.120.50.190/yare-relay or wss://yare.example.com/yare-relay)
    #[arg(long, env = "YARE_RELAY_URL")]
    relay: String,

    /// Shared relay authentication token
    #[arg(long, env = "YARE_RELAY_TOKEN")]
    token: String,

    /// Friendly machine name displayed inside yare (defaults to local hostname)
    #[arg(long, env = "YARE_AGENT_NAME")]
    name: Option<String>,

    /// Default workspace root directory exposed to yare (defaults to $HOME)
    #[arg(long, env = "YARE_AGENT_ROOT")]
    root: Option<String>,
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
    let name = args
        .name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| gethostname::gethostname().to_string_lossy().into_owned());
    let default_root = fs_ops::resolve_default_root(args.root.as_deref());

    let cfg = AgentConfig {
        relay_url: args.relay,
        token: args.token,
        name,
        default_root,
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let ctrl_c_tx = shutdown_tx.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!("shutting down yare-agent...");
        let _ = ctrl_c_tx.send(true);
    });

    run_agent_until_shutdown(cfg, shutdown_rx).await
}
