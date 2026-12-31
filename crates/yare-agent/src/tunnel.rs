use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, anyhow};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{Mutex, mpsc};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use yare_protocol::{
    AgentFrame, ClientFrame, RpcRequest, RpcResponse, agent_respond_handshake, decode_frame,
    encode_frame,
};

use crate::fs_ops;
use crate::pty_ops::{self, LocalPty, LocalStdio};

pub fn build_ws_request(
    url: &str,
    token: &str,
) -> Result<tokio_tungstenite::tungstenite::http::Request<()>> {
    let mut req = url
        .into_client_request()
        .with_context(|| format!("invalid WebSocket URL `{url}`"))?;
    let auth_value = format!("Bearer {token}")
        .parse()
        .context("invalid characters in relay token")?;
    req.headers_mut().insert("Authorization", auth_value);
    Ok(req)
}

pub async fn handle_tunnel(
    relay_ws_base: String,
    token: String,
    session_id: String,
    default_root: String,
) -> Result<()> {
    let base = relay_ws_base.trim_end_matches('/');
    let url = format!("{base}/ws/tunnel?session={session_id}");
    let req = build_ws_request(&url, &token)?;
    let (ws_stream, _) = connect_async(req)
        .await
        .with_context(|| format!("failed to open tunnel WS to `{url}`"))?;
    let (mut ws_tx, mut ws_rx) = ws_stream.split();

    // 1. E2EE Handshake (ClientHello -> AgentHello)
    let client_hello = loop {
        match ws_rx.next().await {
            Some(Ok(Message::Binary(data))) => break data.to_vec(),
            Some(Ok(Message::Ping(p))) => {
                let _ = ws_tx.send(Message::Pong(p)).await;
            }
            Some(Ok(Message::Close(_))) | None => {
                return Err(anyhow!("tunnel closed before E2EE handshake"));
            }
            Some(Err(e)) => return Err(anyhow!("tunnel read error during handshake: {e}")),
            _ => {}
        }
    };

    let (agent_hello, session) =
        agent_respond_handshake(&token, &client_hello).context("E2EE handshake failed")?;
    ws_tx
        .send(Message::Binary(agent_hello.into()))
        .await
        .context("failed to send AgentHello")?;

    let (mut e2e_tx, mut e2e_rx) = session.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<AgentFrame>();
    let ptys: Arc<Mutex<HashMap<u64, Arc<LocalPty>>>> = Arc::new(Mutex::new(HashMap::new()));
    let stdios: Arc<Mutex<HashMap<u64, Arc<LocalStdio>>>> = Arc::new(Mutex::new(HashMap::new()));
    let next_pty_id = Arc::new(AtomicU64::new(1));
    let next_proc_id = Arc::new(AtomicU64::new(1));

    // Writer task: serialize + encrypt every outbound AgentFrame
    let writer_task = tokio::spawn(async move {
        while let Some(frame) = out_rx.recv().await {
            let Ok(plain) = encode_frame(&frame) else {
                continue;
            };
            let Ok(ct) = e2e_tx.encrypt(&plain) else {
                break;
            };
            if ws_tx.send(Message::Binary(ct.into())).await.is_err() {
                break;
            }
        }
        let _ = ws_tx.send(Message::Close(None)).await;
    });

    // Reader loop: decrypt each inbound ClientFrame and dispatch concurrently
    while let Some(msg) = ws_rx.next().await {
        match msg {
            Ok(Message::Binary(ct)) => {
                let plain = match e2e_rx.decrypt(&ct) {
                    Ok(p) => p,
                    Err(e) => {
                        tracing::warn!("tunnel decrypt error (session={session_id}): {e}");
                        break;
                    }
                };
                let frame: ClientFrame = match decode_frame(&plain) {
                    Ok(f) => f,
                    Err(e) => {
                        tracing::warn!("tunnel decode error (session={session_id}): {e}");
                        break;
                    }
                };

                match frame {
                    ClientFrame::Ping => {
                        let _ = out_tx.send(AgentFrame::Pong);
                    }
                    ClientFrame::PtyInput { pty_id, data } => {
                        if let Some(pty) = ptys.lock().await.get(&pty_id).cloned() {
                            tokio::task::spawn_blocking(move || pty.write(&data));
                        }
                    }
                    ClientFrame::PtyResize { pty_id, cols, rows } => {
                        if let Some(pty) = ptys.lock().await.get(&pty_id).cloned() {
                            pty.resize(cols, rows);
                        }
                    }
                    ClientFrame::PtyClose { pty_id } => {
                        if let Some(pty) = ptys.lock().await.remove(&pty_id) {
                            pty.kill();
                        }
                    }
                    ClientFrame::StdioInput { proc_id, data } => {
                        if let Some(proc) = stdios.lock().await.get(&proc_id).cloned() {
                            proc.write(data);
                        }
                    }
                    ClientFrame::StdioClose { proc_id } => {
                        if let Some(proc) = stdios.lock().await.remove(&proc_id) {
                            proc.kill();
                        }
                    }
                    ClientFrame::Request { id, request } => {
                        let out_tx = out_tx.clone();
                        let ptys = Arc::clone(&ptys);
                        let stdios = Arc::clone(&stdios);
                        let next_pty_id = Arc::clone(&next_pty_id);
                        let next_proc_id = Arc::clone(&next_proc_id);
                        let default_root = default_root.clone();
                        tokio::spawn(async move {
                            let result = dispatch_rpc(
                                request,
                                &default_root,
                                &ptys,
                                &stdios,
                                &next_pty_id,
                                &next_proc_id,
                                &out_tx,
                            )
                            .await
                            .map_err(|e| format!("{e:#}"));
                            let _ = out_tx.send(AgentFrame::Response { id, result });
                        });
                    }
                }
            }
            Ok(Message::Close(_)) | Err(_) => break,
            _ => {}
        }
    }

    // Clean up all PTY and stdio children spawned during this tunnel session
    for (_, pty) in ptys.lock().await.drain() {
        pty.kill();
    }
    for (_, proc) in stdios.lock().await.drain() {
        proc.kill();
    }
    drop(out_tx);
    let _ = writer_task.await;
    Ok(())
}

async fn dispatch_rpc(
    req: RpcRequest,
    default_root: &str,
    ptys: &Arc<Mutex<HashMap<u64, Arc<LocalPty>>>>,
    stdios: &Arc<Mutex<HashMap<u64, Arc<LocalStdio>>>>,
    next_pty_id: &AtomicU64,
    next_proc_id: &AtomicU64,
    out_tx: &mpsc::UnboundedSender<AgentFrame>,
) -> Result<RpcResponse> {
    match req {
        RpcRequest::ListDir { path } => Ok(RpcResponse::Entries(fs_ops::list_dir(&path).await?)),
        RpcRequest::Stat { path } => Ok(RpcResponse::Entry(fs_ops::stat(&path).await?)),
        RpcRequest::ReadFile { path } => Ok(RpcResponse::Bytes(fs_ops::read_file(&path).await?)),
        RpcRequest::WriteFile { path, data } => {
            fs_ops::write_file(&path, &data).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::CreateFile { path } => {
            fs_ops::create_file(&path).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::CreateDir { path } => {
            fs_ops::create_dir(&path).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::Rename { from, to } => {
            fs_ops::rename(&from, &to).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::RemoveFile { path } => {
            fs_ops::remove_file(&path).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::RemoveDir { path } => {
            fs_ops::remove_dir(&path).await?;
            Ok(RpcResponse::Ok)
        }
        RpcRequest::ResolveHomeDir => Ok(RpcResponse::Path(default_root.to_string())),
        RpcRequest::OpenPty { cols, rows, cwd } => {
            let pty_id = next_pty_id.fetch_add(1, Ordering::Relaxed);
            let effective_cwd = cwd
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(Some(default_root))
                .map(String::from);
            let pty_out_tx = out_tx.clone();
            let pty = tokio::task::spawn_blocking(move || {
                LocalPty::spawn(pty_id, cols, rows, effective_cwd.as_deref(), pty_out_tx)
            })
            .await
            .context("PTY spawn task panicked")??;
            ptys.lock().await.insert(pty_id, Arc::new(pty));
            Ok(RpcResponse::PtyOpened { pty_id })
        }
        RpcRequest::ExecCommand { command, cwd } => {
            let (stdout, stderr, exit_status) =
                pty_ops::exec_command(&command, cwd.as_deref()).await?;
            Ok(RpcResponse::ExecOutput {
                stdout,
                stderr,
                exit_status,
            })
        }
        RpcRequest::SpawnStdio { command, cwd } => {
            let proc_id = next_proc_id.fetch_add(1, Ordering::Relaxed);
            let effective_cwd = cwd
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(Some(default_root));
            let proc = Arc::new(LocalStdio::spawn(
                proc_id,
                &command,
                effective_cwd,
                out_tx.clone(),
            )?);
            stdios.lock().await.insert(proc_id, proc);
            Ok(RpcResponse::StdioSpawned { proc_id })
        }
    }
}
