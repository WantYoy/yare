use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use yare_remote::{RemoteBackend, StdioEvent};

/// Unified bidirectional byte stream for a local or remote LSP server process.
pub struct LspTransport {
    pub stdin_tx: mpsc::UnboundedSender<Vec<u8>>,
    pub stdout_rx: mpsc::UnboundedReceiver<StdioEvent>,
    close_fn: Option<Box<dyn FnOnce() + Send>>,
}

impl LspTransport {
    pub fn from_channels(
        stdin_tx: mpsc::UnboundedSender<Vec<u8>>,
        stdout_rx: mpsc::UnboundedReceiver<StdioEvent>,
    ) -> Self {
        Self {
            stdin_tx,
            stdout_rx,
            close_fn: None,
        }
    }

    /// Spawns a local LSP server subprocess with piped stdin/stdout/stderr.
    pub fn spawn_local(command: &str, cwd: Option<&str>) -> Result<Self> {
        #[cfg(unix)]
        let mut cmd = {
            let mut c = tokio::process::Command::new("/bin/sh");
            c.arg("-lc").arg(command);
            c
        };

        #[cfg(windows)]
        let mut cmd = {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let mut c = tokio::process::Command::new("cmd.exe");
            c.arg("/S")
                .arg("/C")
                .raw_arg(format!("\"{command}\""))
                .creation_flags(CREATE_NO_WINDOW);
            c
        };

        if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.current_dir(dir);
        }
        cmd.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn local LSP `{command}`"))?;
        let mut stdin = child.stdin.take().context("missing LSP child stdin")?;
        let mut stdout = child.stdout.take().context("missing LSP child stdout")?;
        let mut stderr = child.stderr.take().context("missing LSP child stderr")?;

        let (stdin_tx, mut stdin_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel::<StdioEvent>();
        let (kill_tx, mut kill_rx) = tokio::sync::oneshot::channel::<()>();

        tokio::spawn(async move {
            while let Some(bytes) = stdin_rx.recv().await {
                if stdin.write_all(&bytes).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
            let _ = stdin.shutdown().await;
        });

        let ev_out = ev_tx.clone();
        let out_task = tokio::spawn(async move {
            let mut buf = [0u8; 8192];
            loop {
                match stdout.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if ev_out.send(StdioEvent::Stdout(buf[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let ev_err = ev_tx.clone();
        let err_task = tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            loop {
                match stderr.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if ev_err.send(StdioEvent::Stderr(buf[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        tokio::spawn(async move {
            let code = tokio::select! {
                status = child.wait() => {
                    status.ok().and_then(|s| s.code()).and_then(|c| u32::try_from(c).ok())
                }
                _ = &mut kill_rx => {
                    let _ = child.kill().await;
                    None
                }
            };
            let _ = out_task.await;
            let _ = err_task.await;
            let _ = ev_tx.send(StdioEvent::Exited(code));
        });

        Ok(Self {
            stdin_tx,
            stdout_rx: ev_rx,
            close_fn: Some(Box::new(move || {
                let _ = kill_tx.send(());
            })),
        })
    }

    /// Spawns a remote LSP server directly on the connected SSH or E2EE Relay host.
    pub async fn spawn_remote(
        backend: &Arc<dyn RemoteBackend>,
        command: &str,
        cwd: Option<&str>,
    ) -> Result<Self> {
        let session = backend
            .spawn_stdio(command, cwd)
            .await
            .with_context(|| format!("failed to spawn remote LSP `{command}`"))?;
        let writer = session.writer;
        let writer_close = writer.clone();

        let (stdin_tx, mut stdin_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        tokio::spawn(async move {
            while let Some(bytes) = stdin_rx.recv().await {
                if writer.write_bytes(bytes).is_err() {
                    break;
                }
            }
            writer.close();
        });

        Ok(Self {
            stdin_tx,
            stdout_rx: session.events,
            close_fn: Some(Box::new(move || {
                writer_close.close();
            })),
        })
    }

    pub fn close(&mut self) {
        if let Some(f) = self.close_fn.take() {
            f();
        }
    }
}

impl Drop for LspTransport {
    fn drop(&mut self) {
        self.close();
    }
}
