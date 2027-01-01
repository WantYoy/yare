use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

/// Metadata describing an online cloud computer registered with `yare-relay`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineInfo {
    pub id: String,
    pub name: String,
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub default_root: String,
    pub connected_at_epoch_secs: u64,
}

/// Control messages sent from `yare-agent` -> `yare-relay`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentControlMsg {
    Register {
        name: String,
        hostname: String,
        os: String,
        arch: String,
        default_root: String,
    },
    Heartbeat,
}

/// Control messages sent from `yare-relay` -> `yare-agent`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RelayControlMsg {
    Registered {
        machine: MachineInfo,
    },
    OpenTunnel {
        session_id: String,
        #[serde(default)]
        udp_rendezvous_ports: Vec<u16>,
    },
    Error {
        message: String,
    },
}

/// First text/JSON message sent from `yare-relay` -> `yare` client on `/ws/client`
/// before binary E2EE frames begin, advertising the session ID and UDP rendezvous ports
/// (2 ports enable exact Cone vs Symmetric NAT classification).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientTunnelSetup {
    pub session_id: String,
    #[serde(default)]
    pub udp_rendezvous_ports: Vec<u16>,
}

/// Constant-time token comparison to avoid timing side-channels.
pub fn constant_time_token_eq(expected: &str, provided: &str) -> bool {
    if expected.is_empty() || expected.len() != provided.len() {
        return false;
    }
    bool::from(expected.as_bytes().ct_eq(provided.as_bytes()))
}
