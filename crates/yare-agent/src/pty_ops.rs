use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::sync::mpsc;
use yare_protocol::AgentFrame;

pub struct LocalPty {
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
}

impl LocalPty {
    pub fn spawn(
        pty_id: u64,
        cols: u32,
        rows: u32,
        cwd: Option<&str>,
        out_tx: mpsc::UnboundedSender<AgentFrame>,
    ) -> Result<Self> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.clamp(2, 500) as u16,
                cols: cols.clamp(10, 500) as u16,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("failed to allocate local PTY")?;

        let mut cmd = default_shell_command();
        cmd.env("TERM", "xterm-256color");
        if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.cwd(dir);
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .context("failed to spawn shell inside PTY")?;
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .context("failed to clone PTY reader")?;
        let writer = pair
            .master
            .take_writer()
            .context("failed to acquire PTY writer")?;

        let child_arc: Arc<Mutex<Box<dyn Child + Send + Sync>>> = Arc::new(Mutex::new(child));
        let child_for_thread = Arc::clone(&child_arc);

        std::thread::Builder::new()
            .name(format!("yare-pty-{pty_id}"))
            .spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if out_tx
                                .send(AgentFrame::PtyOutput {
                                    pty_id,
                                    data: buf[..n].to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let exit_code = child_for_thread
                    .lock()
                    .ok()
                    .and_then(|mut c| c.wait().ok())
                    .map(|status| status.exit_code());
                let _ = out_tx.send(AgentFrame::PtyExited { pty_id, exit_code });
            })
            .context("failed to spawn PTY reader thread")?;

        Ok(Self {
            master: Mutex::new(pair.master),
            writer: Mutex::new(writer),
            child: child_arc,
        })
    }

    pub fn write(&self, data: &[u8]) {
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.write_all(data);
            let _ = w.flush();
        }
    }

    pub fn resize(&self, cols: u32, rows: u32) {
        if let Ok(m) = self.master.lock() {
            let _ = m.resize(PtySize {
                rows: rows.clamp(2, 500) as u16,
                cols: cols.clamp(10, 500) as u16,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }

    pub fn kill(&self) {
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
        }
    }
}

impl Drop for LocalPty {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(unix)]
fn default_shell_command() -> CommandBuilder {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty() && std::path::Path::new(s).exists())
        .or_else(|| {
            ["/bin/bash", "/usr/bin/bash", "/bin/sh"]
                .into_iter()
                .find(|p| std::path::Path::new(p).exists())
                .map(String::from)
        })
        .unwrap_or_else(|| "/bin/sh".to_string());
    let mut cmd = CommandBuilder::new(shell);
    cmd.arg("-l");
    cmd
}

#[cfg(windows)]
fn default_shell_command() -> CommandBuilder {
    CommandBuilder::new("powershell.exe")
}

pub async fn exec_command(
    command: &str,
    cwd: Option<&str>,
) -> Result<(Vec<u8>, Vec<u8>, Option<u32>)> {
    #[cfg(unix)]
    let mut cmd = {
        let mut c = tokio::process::Command::new("/bin/sh");
        c.arg("-lc").arg(command);
        c
    };

    #[cfg(windows)]
    let mut cmd = {
        let mut c = tokio::process::Command::new("cmd.exe");
        c.arg("/C").arg(command);
        c
    };

    if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.current_dir(dir);
    }

    let out = cmd
        .output()
        .await
        .with_context(|| format!("failed to execute `{command}`"))?;
    let code = out.status.code().and_then(|c| u32::try_from(c).ok());
    Ok((out.stdout, out.stderr, code))
}
