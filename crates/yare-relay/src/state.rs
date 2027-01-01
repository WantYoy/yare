use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::ws::WebSocket;
use tokio::sync::{Mutex, RwLock, mpsc, oneshot};
use yare_protocol::{MachineInfo, RelayControlMsg, constant_time_token_eq};

pub struct RegisteredAgent {
    pub conn_id: String,
    pub info: MachineInfo,
    pub control_tx: mpsc::UnboundedSender<RelayControlMsg>,
}

pub struct RelayState {
    pub token: String,
    pub bin_dir: Option<PathBuf>,
    pub public_base_url: Option<String>,
    pub udp_rendezvous_port: Option<u16>,
    pub agents: RwLock<HashMap<String, RegisteredAgent>>,
    pub pending_tunnels: Mutex<HashMap<String, oneshot::Sender<WebSocket>>>,
}

impl RelayState {
    pub fn new(
        token: String,
        bin_dir: Option<PathBuf>,
        public_base_url: Option<String>,
        udp_rendezvous_port: Option<u16>,
    ) -> Arc<Self> {
        Arc::new(Self {
            token,
            bin_dir,
            public_base_url,
            udp_rendezvous_port,
            agents: RwLock::new(HashMap::new()),
            pending_tunnels: Mutex::new(HashMap::new()),
        })
    }

    pub fn verify_token(&self, provided: &str) -> bool {
        constant_time_token_eq(&self.token, provided)
    }

    pub async fn online_machines(&self) -> Vec<MachineInfo> {
        let map = self.agents.read().await;
        let mut list: Vec<MachineInfo> = map.values().map(|a| a.info.clone()).collect();
        list.sort_by_key(|a| a.name.to_lowercase());
        list
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn register_agent(
        &self,
        conn_id: String,
        name: String,
        hostname: String,
        os: String,
        arch: String,
        default_root: String,
        control_tx: mpsc::UnboundedSender<RelayControlMsg>,
    ) -> MachineInfo {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let clean_name = if name.trim().is_empty() {
            hostname.clone()
        } else {
            name.trim().to_string()
        };

        let mut map = self.agents.write().await;
        // Reuse exact machine ID when the same machine reconnects cleanly.
        let id = clean_name.clone();
        let info = MachineInfo {
            id: id.clone(),
            name: clean_name,
            hostname,
            os,
            arch,
            default_root,
            connected_at_epoch_secs: now,
        };
        map.insert(
            id,
            RegisteredAgent {
                conn_id,
                info: info.clone(),
                control_tx,
            },
        );
        info
    }

    pub async fn unregister_agent(&self, machine_id: &str, conn_id: &str) {
        let mut map = self.agents.write().await;
        if map
            .get(machine_id)
            .is_some_and(|agent| agent.conn_id == conn_id)
        {
            map.remove(machine_id);
        }
    }
}
