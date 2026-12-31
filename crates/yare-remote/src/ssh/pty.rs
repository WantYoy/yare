use anyhow::{Context, Result};
use russh::ChannelMsg;
use russh::client::Handle;
use tokio::sync::mpsc;

use crate::ssh::client::SshClientHandler;
use crate::types::{
    ExecOutput, PtyCommand, PtyEvent, PtySession, PtyWriter, StdioCommand, StdioEvent,
    StdioSession, StdioWriter,
};

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

pub(crate) async fn open_pty(
    handle: &Handle<SshClientHandler>,
    cols: u32,
    rows: u32,
    cwd: Option<&str>,
) -> Result<PtySession> {
    let mut channel = handle
        .channel_open_session()
        .await
        .context("failed to open SSH session channel for PTY")?;

    channel
        .request_pty(true, "xterm-256color", cols.max(1), rows.max(1), 0, 0, &[])
        .await
        .context("failed to request remote PTY")?;

    channel
        .request_shell(true)
        .await
        .context("failed to start remote login shell")?;

    if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
        let cmd = format!("cd {} && clear\n", shell_single_quote(dir));
        let _ = channel.data(cmd.as_bytes()).await;
    }

    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<PtyCommand>();
    let (ev_tx, ev_rx) = mpsc::unbounded_channel::<PtyEvent>();

    tokio::spawn(async move {
        let mut exit_code: Option<u32> = None;
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(PtyCommand::Input(bytes)) => {
                            if channel.data(bytes.as_slice()).await.is_err() {
                                break;
                            }
                        }
                        Some(PtyCommand::Resize { cols, rows }) => {
                            let _ = channel.window_change(cols, rows, 0, 0).await;
                        }
                        Some(PtyCommand::Close) | None => {
                            let _ = channel.eof().await;
                            let _ = channel.close().await;
                            break;
                        }
                    }
                }
                msg = channel.wait() => {
                    match msg {
                        Some(ChannelMsg::Data { data }) => {
                            if ev_tx.send(PtyEvent::Output(data.to_vec())).is_err() {
                                break;
                            }
                        }
                        Some(ChannelMsg::ExtendedData { data, .. }) => {
                            if ev_tx.send(PtyEvent::Output(data.to_vec())).is_err() {
                                break;
                            }
                        }
                        Some(ChannelMsg::ExitStatus { exit_status }) => {
                            exit_code = Some(exit_status);
                        }
                        Some(ChannelMsg::Eof | ChannelMsg::Close) | None => {
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }
        let _ = ev_tx.send(PtyEvent::Exited(exit_code));
    });

    Ok(PtySession {
        writer: PtyWriter { tx: cmd_tx },
        events: ev_rx,
    })
}

pub(crate) async fn exec_command(
    handle: &Handle<SshClientHandler>,
    command: &str,
    cwd: Option<&str>,
) -> Result<ExecOutput> {
    let mut channel = handle
        .channel_open_session()
        .await
        .context("failed to open SSH channel for exec")?;

    let full_cmd = match cwd.map(str::trim).filter(|s| !s.is_empty()) {
        Some(dir) => format!("cd {} && {}", shell_single_quote(dir), command),
        None => command.to_string(),
    };

    channel
        .exec(true, full_cmd.as_bytes())
        .await
        .context("failed to execute remote command")?;

    let mut out = ExecOutput::default();
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { data } => out.stdout.extend_from_slice(&data),
            ChannelMsg::ExtendedData { data, .. } => out.stderr.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status } => out.exit_status = Some(exit_status),
            ChannelMsg::Eof | ChannelMsg::Close => break,
            _ => {}
        }
    }

    Ok(out)
}

/// Spawns a binary 8-bit stdio subprocess over an SSH exec channel (no PTY) for remote LSP servers.
pub(crate) async fn spawn_stdio(
    handle: &Handle<SshClientHandler>,
    command: &str,
    cwd: Option<&str>,
) -> Result<StdioSession> {
    let mut channel = handle
        .channel_open_session()
        .await
        .context("failed to open SSH channel for stdio subprocess")?;

    let full_cmd = match cwd.map(str::trim).filter(|s| !s.is_empty()) {
        Some(dir) => format!("cd {} && {}", shell_single_quote(dir), command),
        None => command.to_string(),
    };

    channel
        .exec(true, full_cmd.as_bytes())
        .await
        .context("failed to launch remote stdio subprocess")?;

    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<StdioCommand>();
    let (ev_tx, ev_rx) = mpsc::unbounded_channel::<StdioEvent>();

    tokio::spawn(async move {
        let mut exit_code: Option<u32> = None;
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(StdioCommand::Input(bytes)) => {
                            if channel.data(bytes.as_slice()).await.is_err() {
                                break;
                            }
                        }
                        Some(StdioCommand::Close) | None => {
                            let _ = channel.eof().await;
                            let _ = channel.close().await;
                            break;
                        }
                    }
                }
                msg = channel.wait() => {
                    match msg {
                        Some(ChannelMsg::Data { data }) => {
                            if ev_tx.send(StdioEvent::Stdout(data.to_vec())).is_err() {
                                break;
                            }
                        }
                        Some(ChannelMsg::ExtendedData { data, .. }) => {
                            if ev_tx.send(StdioEvent::Stderr(data.to_vec())).is_err() {
                                break;
                            }
                        }
                        Some(ChannelMsg::ExitStatus { exit_status }) => {
                            exit_code = Some(exit_status);
                        }
                        Some(ChannelMsg::Eof | ChannelMsg::Close) | None => {
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }
        let _ = ev_tx.send(StdioEvent::Exited(exit_code));
    });

    Ok(StdioSession {
        writer: StdioWriter { tx: cmd_tx },
        events: ev_rx,
    })
}
