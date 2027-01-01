use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;
use yare_protocol::{AgentControlMsg, ClientTunnelSetup, RelayControlMsg};

use crate::state::RelayState;

pub fn build_router(state: Arc<RelayState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/machines", get(list_machines))
        .route("/ws/agent", get(ws_agent))
        .route("/ws/client", get(ws_client))
        .route("/ws/tunnel", get(ws_tunnel))
        .route("/install.sh", get(install_script))
        .route("/bin/{filename}", get(download_binary))
        .with_state(state)
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    online_machines: usize,
}

async fn health(State(state): State<Arc<RelayState>>) -> Json<HealthResponse> {
    let online_machines = state.agents.read().await.len();
    Json(HealthResponse {
        status: "ok",
        online_machines,
    })
}

#[derive(Deserialize)]
struct AuthQuery {
    token: Option<String>,
}

#[derive(Deserialize)]
struct ClientQuery {
    machine: String,
    token: Option<String>,
}

#[derive(Deserialize)]
struct TunnelQuery {
    session: String,
    token: Option<String>,
}

fn extract_token(headers: &HeaderMap, query_token: Option<&str>) -> Option<String> {
    if let Some(auth_val) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        && let Some(bearer) = auth_val.strip_prefix("Bearer ")
    {
        return Some(bearer.trim().to_string());
    }
    query_token.map(|s| s.to_string())
}

fn check_auth(
    state: &RelayState,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Result<(), StatusCode> {
    let Some(token) = extract_token(headers, query_token) else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    if state.verify_token(&token) {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

async fn list_machines(
    State(state): State<Arc<RelayState>>,
    headers: HeaderMap,
    Query(query): Query<AuthQuery>,
) -> Result<Json<Vec<yare_protocol::MachineInfo>>, StatusCode> {
    check_auth(&state, &headers, query.token.as_deref())?;
    Ok(Json(state.online_machines().await))
}

async fn ws_agent(
    State(state): State<Arc<RelayState>>,
    headers: HeaderMap,
    Query(query): Query<AuthQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    check_auth(&state, &headers, query.token.as_deref())?;
    Ok(ws.on_upgrade(move |socket| handle_agent_control(state, socket)))
}

async fn handle_agent_control(state: Arc<RelayState>, mut socket: WebSocket) {
    let conn_id = Uuid::new_v4().to_string();

    // First message must be AgentControlMsg::Register
    let register_msg = match tokio::time::timeout(Duration::from_secs(15), socket.recv()).await {
        Ok(Some(Ok(Message::Text(txt)))) => serde_json::from_str::<AgentControlMsg>(&txt).ok(),
        _ => None,
    };

    let Some(AgentControlMsg::Register {
        name,
        hostname,
        os,
        arch,
        default_root,
    }) = register_msg
    else {
        let _ = socket
            .send(Message::Close(Some(CloseFrame {
                code: 1008,
                reason: "expected register message".into(),
            })))
            .await;
        return;
    };

    let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel::<RelayControlMsg>();
    let info = state
        .register_agent(
            conn_id.clone(),
            name,
            hostname,
            os,
            arch,
            default_root,
            ctrl_tx,
        )
        .await;
    let machine_id = info.id.clone();
    tracing::info!(
        "agent online: id={} host={} ({}/{})",
        info.id,
        info.hostname,
        info.os,
        info.arch
    );

    let ack = RelayControlMsg::Registered { machine: info };
    if let Ok(json) = serde_json::to_string(&ack)
        && socket.send(Message::Text(json.into())).await.is_err()
    {
        state.unregister_agent(&machine_id, &conn_id).await;
        return;
    }

    let mut ping_interval = tokio::time::interval(Duration::from_secs(25));
    ping_interval.tick().await;

    loop {
        tokio::select! {
            ctrl = ctrl_rx.recv() => {
                let Some(msg) = ctrl else { break };
                if let Ok(json) = serde_json::to_string(&msg)
                    && socket.send(Message::Text(json.into())).await.is_err()
                {
                    break;
                }
            }
            _ = ping_interval.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(txt))) => {
                        if let Ok(AgentControlMsg::Heartbeat) = serde_json::from_str::<AgentControlMsg>(&txt) {
                            // Keepalive acknowledged implicitly
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if socket.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
        }
    }

    state.unregister_agent(&machine_id, &conn_id).await;
    tracing::info!("agent offline: id={machine_id}");
}

async fn ws_client(
    State(state): State<Arc<RelayState>>,
    headers: HeaderMap,
    Query(query): Query<ClientQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    check_auth(&state, &headers, query.token.as_deref())?;
    let machine_id = query.machine;
    Ok(ws.on_upgrade(move |socket| handle_client_tunnel(state, machine_id, socket)))
}

async fn handle_client_tunnel(state: Arc<RelayState>, machine_id: String, mut client_ws: WebSocket) {
    let agent_tx = {
        let map = state.agents.read().await;
        map.get(&machine_id).map(|a| a.control_tx.clone())
    };

    let Some(agent_tx) = agent_tx else {
        let _ = client_ws
            .send(Message::Close(Some(CloseFrame {
                code: 1011,
                reason: format!("machine `{machine_id}` is offline").into(),
            })))
            .await;
        return;
    };

    let session_id = Uuid::new_v4().to_string();
    let (pair_tx, pair_rx) = oneshot::channel::<WebSocket>();
    state
        .pending_tunnels
        .lock()
        .await
        .insert(session_id.clone(), pair_tx);

    if agent_tx
        .send(RelayControlMsg::OpenTunnel {
            session_id: session_id.clone(),
            udp_rendezvous_ports: state.udp_rendezvous_ports.clone(),
        })
        .is_err()
    {
        state.pending_tunnels.lock().await.remove(&session_id);
        let _ = client_ws
            .send(Message::Close(Some(CloseFrame {
                code: 1011,
                reason: "failed to reach target agent".into(),
            })))
            .await;
        return;
    }

    let agent_ws = match tokio::time::timeout(Duration::from_secs(12), pair_rx).await {
        Ok(Ok(ws)) => ws,
        _ => {
            state.pending_tunnels.lock().await.remove(&session_id);
            let _ = client_ws
                .send(Message::Close(Some(CloseFrame {
                    code: 1011,
                    reason: "timed out waiting for agent tunnel".into(),
                })))
                .await;
            return;
        }
    };

    // Advertise session ID & UDP rendezvous ports to the client before E2EE binary frames
    let setup = ClientTunnelSetup {
        session_id: session_id.clone(),
        udp_rendezvous_ports: state.udp_rendezvous_ports.clone(),
    };
    if let Ok(json) = serde_json::to_string(&setup)
        && client_ws.send(Message::Text(json.into())).await.is_err()
    {
        return;
    }

    tracing::info!("tunnel paired: machine={machine_id} session={session_id}");
    splice_websockets(client_ws, agent_ws).await;
    tracing::info!("tunnel closed: machine={machine_id} session={session_id}");
}

async fn ws_tunnel(
    State(state): State<Arc<RelayState>>,
    headers: HeaderMap,
    Query(query): Query<TunnelQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    check_auth(&state, &headers, query.token.as_deref())?;
    let session_id = query.session;
    Ok(ws.on_upgrade(move |socket| async move {
        let sender = state.pending_tunnels.lock().await.remove(&session_id);
        if let Some(tx) = sender {
            let _ = tx.send(socket);
        } else {
            let mut s = socket;
            let _ = s
                .send(Message::Close(Some(CloseFrame {
                    code: 1008,
                    reason: "unknown or expired tunnel session".into(),
                })))
                .await;
        }
    }))
}

async fn splice_websockets(client_ws: WebSocket, agent_ws: WebSocket) {
    let (mut c_tx, mut c_rx) = client_ws.split();
    let (mut a_tx, mut a_rx) = agent_ws.split();

    let c2a = async {
        while let Some(Ok(msg)) = c_rx.next().await {
            match msg {
                Message::Binary(data) => {
                    if a_tx.send(Message::Binary(data)).await.is_err() {
                        break;
                    }
                }
                Message::Text(text) => {
                    if a_tx.send(Message::Text(text)).await.is_err() {
                        break;
                    }
                }
                Message::Ping(p) => {
                    let _ = a_tx.send(Message::Ping(p)).await;
                }
                Message::Pong(p) => {
                    let _ = a_tx.send(Message::Pong(p)).await;
                }
                Message::Close(_) => {
                    let _ = a_tx.send(Message::Close(None)).await;
                    break;
                }
            }
        }
    };

    let a2c = async {
        while let Some(Ok(msg)) = a_rx.next().await {
            match msg {
                Message::Binary(data) => {
                    if c_tx.send(Message::Binary(data)).await.is_err() {
                        break;
                    }
                }
                Message::Text(text) => {
                    if c_tx.send(Message::Text(text)).await.is_err() {
                        break;
                    }
                }
                Message::Ping(p) => {
                    let _ = c_tx.send(Message::Ping(p)).await;
                }
                Message::Pong(p) => {
                    let _ = c_tx.send(Message::Pong(p)).await;
                }
                Message::Close(_) => {
                    let _ = c_tx.send(Message::Close(None)).await;
                    break;
                }
            }
        }
    };

    tokio::select! {
        _ = c2a => {}
        _ = a2c => {}
    }
}

async fn install_script(
    State(state): State<Arc<RelayState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let base_http = state.public_base_url.clone().unwrap_or_else(|| {
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("127.0.0.1:7443");
        format!("http://{host}/yare-relay")
    });
    let base_http = base_http.trim_end_matches('/');
    let base_ws = if let Some(rest) = base_http.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base_http.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("ws://{base_http}")
    };

    let script = format!(
        r#"#!/bin/sh
set -eu

RELAY_HTTP="{base_http}"
RELAY_WS="{base_ws}"
TOKEN=""
NAME="$(hostname)"
ROOT_DIR="$HOME"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --token) TOKEN="$2"; shift 2 ;;
    --name) NAME="$2"; shift 2 ;;
    --root) ROOT_DIR="$2"; shift 2 ;;
    --relay) RELAY_WS="$2"; shift 2 ;;
    *) echo "Unknown arg: $1" >&2; exit 1 ;;
  esac
done

if [ -z "$TOKEN" ]; then
  echo "Usage: curl -fsSL $RELAY_HTTP/install.sh | sh -s -- --token <TOKEN> [--name <NAME>] [--root <DIR>]" >&2
  exit 1
fi

ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|amd64) BIN_NAME="yare-agent-linux-x86_64" ;;
  aarch64|arm64) BIN_NAME="yare-agent-linux-aarch64" ;;
  *) echo "Unsupported arch: $ARCH" >&2; exit 1 ;;
esac

INSTALL_DIR="$HOME/.local/bin"
mkdir -p "$INSTALL_DIR"
TARGET="$INSTALL_DIR/yare-agent"

echo "[yare-agent] Downloading $BIN_NAME from $RELAY_HTTP/bin/$BIN_NAME ..."
curl -fsSL "$RELAY_HTTP/bin/$BIN_NAME" -o "$TARGET.tmp"
chmod +x "$TARGET.tmp"
mv "$TARGET.tmp" "$TARGET"

echo "[yare-agent] Connecting machine '$NAME' (root: $ROOT_DIR) to $RELAY_WS ..."
exec "$TARGET" --relay "$RELAY_WS" --token "$TOKEN" --name "$NAME" --root "$ROOT_DIR"
"#
    );

    (
        [(header::CONTENT_TYPE, "text/x-shellscript; charset=utf-8")],
        script,
    )
}

async fn download_binary(
    State(state): State<Arc<RelayState>>,
    AxumPath(filename): AxumPath<String>,
) -> Result<Response, StatusCode> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let Some(bin_dir) = &state.bin_dir else {
        return Err(StatusCode::NOT_FOUND);
    };
    let path = bin_dir.join(&filename);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response())
}
