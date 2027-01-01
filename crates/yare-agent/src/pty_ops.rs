use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(windows)]
use std::sync::Condvar;
#[cfg(windows)]
use std::time::Duration;

use anyhow::{Context, Result};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use yare_protocol::AgentFrame;

pub struct LocalPty {
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    pending_resize: Mutex<Option<(u32, u32)>>,
    resize_in_flight: AtomicBool,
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
        let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(
            pair.master
                .take_writer()
                .context("failed to acquire PTY writer")?,
        ));
        #[cfg(windows)]
        let writer_for_reader = Arc::clone(&writer);
        #[cfg(windows)]
        let conpty_ready = Arc::new((Mutex::new(false), Condvar::new()));
        #[cfg(windows)]
        let conpty_ready_for_reader = Arc::clone(&conpty_ready);

        let child_arc: Arc<Mutex<Box<dyn Child + Send + Sync>>> = Arc::new(Mutex::new(child));
        let child_for_thread = Arc::clone(&child_arc);

        std::thread::Builder::new()
            .name(format!("yare-pty-{pty_id}"))
            .spawn(move || {
                let mut buf = [0u8; 16384];
                #[cfg(windows)]
                let mut dsr_state = 0usize;
                #[cfg(windows)]
                let mut signaled_ready = false;
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let chunk = &buf[..n];
                            #[cfg(windows)]
                            {
                                // portable-pty enables PSEUDOCONSOLE_INHERIT_CURSOR on Windows,
                                // which makes ConHost emit ESC[6n and block child output until
                                // the host replies with ESC[<row>;<col>R.
                                let queries = count_dsr_cursor_queries(&mut dsr_state, chunk);
                                if queries > 0
                                    && let Ok(mut w) = writer_for_reader.lock()
                                {
                                    for _ in 0..queries {
                                        let _ = w.write_all(b"\x1b[1;1R");
                                    }
                                    let _ = w.flush();
                                }
                                if !signaled_ready && (queries > 0 || dsr_state == 0) {
                                    signaled_ready = true;
                                    let (lock, cvar) = &*conpty_ready_for_reader;
                                    if let Ok(mut ready) = lock.lock() {
                                        *ready = true;
                                        cvar.notify_all();
                                    }
                                }
                            }
                            if out_tx
                                .send(AgentFrame::PtyOutput {
                                    pty_id,
                                    data: chunk.to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                #[cfg(windows)]
                if !signaled_ready {
                    let (lock, cvar) = &*conpty_ready_for_reader;
                    if let Ok(mut ready) = lock.lock() {
                        *ready = true;
                        cvar.notify_all();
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

        // Give Windows ConPTY a brief moment to complete its initial ESC[6n -> ESC[1;1R
        // handshake before returning so subsequent client PtyInput cannot race ahead of it.
        #[cfg(windows)]
        {
            let (lock, cvar) = &*conpty_ready;
            if let Ok(guard) = lock.lock() {
                let _ = cvar.wait_timeout_while(guard, Duration::from_millis(500), |ready| !*ready);
            }
        }

        Ok(Self {
            master: Mutex::new(pair.master),
            writer,
            child: child_arc,
            pending_resize: Mutex::new(None),
            resize_in_flight: AtomicBool::new(false),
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

    /// Coalesces rapid resize requests and executes them off the async reactor so
    /// ConPTY / SIGWINCH redraws never stall the transport loop.
    pub fn schedule_resize(self: &Arc<Self>, cols: u32, rows: u32) {
        if let Ok(mut slot) = self.pending_resize.lock() {
            *slot = Some((cols, rows));
        }
        if self
            .resize_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            loop {
                let next = this.pending_resize.lock().ok().and_then(|mut s| s.take());
                match next {
                    Some((c, r)) => this.resize(c, r),
                    None => {
                        this.resize_in_flight.store(false, Ordering::Release);
                        // Re-check in case another resize raced before storing false
                        let raced = this.pending_resize.lock().ok().is_some_and(|s| s.is_some());
                        if raced
                            && this
                                .resize_in_flight
                                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                                .is_ok()
                        {
                            continue;
                        }
                        break;
                    }
                }
            }
        });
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
    // Use the system default command processor (COMSPEC / cmd.exe) for fast startup and clean
    // ConPTY rendering; users can still invoke powershell/pwsh interactively inside the session.
    CommandBuilder::new_default_prog()
}

/// Counts occurrences of VT100 Device Status Report cursor-position queries (`ESC [ 6 n`)
/// across arbitrarily chunked byte streams.
#[cfg_attr(not(windows), allow(dead_code))]
fn count_dsr_cursor_queries(state: &mut usize, bytes: &[u8]) -> usize {
    const PATTERN: &[u8] = b"\x1b[6n";
    let mut hits = 0usize;
    for &b in bytes {
        if b == PATTERN[*state] {
            *state += 1;
            if *state == PATTERN.len() {
                hits += 1;
                *state = 0;
            }
        } else if b == PATTERN[0] {
            *state = 1;
        } else {
            *state = 0;
        }
    }
    hits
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

/// Long-lived binary 8-bit stdio subprocess (used for remote LSP servers over Relay).
pub struct LocalStdio {
    stdin_tx: mpsc::UnboundedSender<Vec<u8>>,
    kill_tx: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl LocalStdio {
    pub fn spawn(
        proc_id: u64,
        command: &str,
        cwd: Option<&str>,
        out_tx: mpsc::UnboundedSender<AgentFrame>,
    ) -> Result<Self> {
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
            .with_context(|| format!("failed to spawn stdio process `{command}`"))?;
        let mut stdin = child.stdin.take().context("missing child stdin")?;
        let mut stdout = child.stdout.take().context("missing child stdout")?;
        let mut stderr = child.stderr.take().context("missing child stderr")?;

        let (stdin_tx, mut stdin_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (kill_tx, mut kill_rx) = tokio::sync::oneshot::channel::<()>();

        tokio::spawn(async move {
            while let Some(bytes) = stdin_rx.recv().await {
                if stdin.write_all(&bytes).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
            let _ = stdin.shutdown().await;
        });

        let out_stdout = out_tx.clone();
        let stdout_task = tokio::spawn(async move {
            let mut buf = [0u8; 8192];
            loop {
                match stdout.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if out_stdout
                            .send(AgentFrame::StdioStdout {
                                proc_id,
                                data: buf[..n].to_vec(),
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });

        let out_stderr = out_tx.clone();
        let stderr_task = tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            loop {
                match stderr.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if out_stderr
                            .send(AgentFrame::StdioStderr {
                                proc_id,
                                data: buf[..n].to_vec(),
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });

        tokio::spawn(async move {
            let exit_code = tokio::select! {
                status = child.wait() => {
                    status.ok().and_then(|s| s.code()).and_then(|c| u32::try_from(c).ok())
                }
                _ = &mut kill_rx => {
                    let _ = child.kill().await;
                    None
                }
            };
            let _ = stdout_task.await;
            let _ = stderr_task.await;
            let _ = out_tx.send(AgentFrame::StdioExited { proc_id, exit_code });
        });

        Ok(Self {
            stdin_tx,
            kill_tx: Mutex::new(Some(kill_tx)),
        })
    }

    pub fn write(&self, data: Vec<u8>) {
        let _ = self.stdin_tx.send(data);
    }

    pub fn kill(&self) {
        if let Ok(mut guard) = self.kill_tx.lock()
            && let Some(tx) = guard.take()
        {
            let _ = tx.send(());
        }
    }
}

impl Drop for LocalStdio {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_dsr_cursor_queries_across_chunks() {
        let mut st = 0;
        assert_eq!(count_dsr_cursor_queries(&mut st, b"hello \x1b["), 0);
        assert_eq!(count_dsr_cursor_queries(&mut st, b"6n world\x1b[6n"), 2);
        assert_eq!(count_dsr_cursor_queries(&mut st, b"\x1b\x1b[6n"), 1);
        assert_eq!(count_dsr_cursor_queries(&mut st, b"\x1b[5n"), 0);
    }
}
