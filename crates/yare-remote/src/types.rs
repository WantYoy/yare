use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub size: u64,
    pub modified_epoch_secs: Option<u64>,
    pub permissions: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionInfo {
    pub label: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub root_dir: String,
    pub remote_os: Option<String>,
    pub remote_arch: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ExecOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_status: Option<u32>,
}

#[derive(Debug, Clone)]
pub enum PtyEvent {
    Output(Vec<u8>),
    Exited(Option<u32>),
}

#[derive(Debug)]
pub enum PtyCommand {
    Input(Vec<u8>),
    Resize { cols: u32, rows: u32 },
    Close,
}

#[derive(Clone)]
pub struct PtyWriter {
    pub(crate) tx: mpsc::UnboundedSender<PtyCommand>,
}

impl PtyWriter {
    /// Creates an in-memory `(PtyWriter, Receiver<PtyCommand>)` pair (useful for tests/adapters).
    pub fn channel() -> (Self, mpsc::UnboundedReceiver<PtyCommand>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Self { tx }, rx)
    }

    pub fn write_bytes(&self, data: Vec<u8>) -> Result<(), String> {
        self.tx
            .send(PtyCommand::Input(data))
            .map_err(|_| "terminal session closed".to_string())
    }

    pub fn resize(&self, cols: u32, rows: u32) -> Result<(), String> {
        self.tx
            .send(PtyCommand::Resize {
                cols: cols.max(1),
                rows: rows.max(1),
            })
            .map_err(|_| "terminal session closed".to_string())
    }

    pub fn close(&self) {
        let _ = self.tx.send(PtyCommand::Close);
    }
}

pub struct PtySession {
    pub writer: PtyWriter,
    pub events: mpsc::UnboundedReceiver<PtyEvent>,
}

/// Events emitted by a binary 8-bit remote stdio subprocess (used for remote LSP servers).
#[derive(Debug)]
pub enum StdioEvent {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Exited(Option<u32>),
}

#[derive(Debug)]
pub enum StdioCommand {
    Input(Vec<u8>),
    Close,
}

#[derive(Clone)]
pub struct StdioWriter {
    pub(crate) tx: mpsc::UnboundedSender<StdioCommand>,
}

impl StdioWriter {
    pub fn channel() -> (Self, mpsc::UnboundedReceiver<StdioCommand>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Self { tx }, rx)
    }

    pub fn write_bytes(&self, data: Vec<u8>) -> Result<(), String> {
        self.tx
            .send(StdioCommand::Input(data))
            .map_err(|_| "stdio process closed".to_string())
    }

    pub fn close(&self) {
        let _ = self.tx.send(StdioCommand::Close);
    }
}

pub struct StdioSession {
    pub writer: StdioWriter,
    pub events: mpsc::UnboundedReceiver<StdioEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyDecision {
    AcceptOnce,
    AcceptAndTrust,
    Reject,
}

pub struct HostKeyPrompt {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
    pub key_changed: bool,
    pub responder: oneshot::Sender<HostKeyDecision>,
}

/// Join a POSIX remote parent path and child name cleanly regardless of local OS.
pub fn join_remote_path(parent: &str, child: &str) -> String {
    let child = child.trim_start_matches('/');
    if parent.is_empty() {
        return format!("/{child}");
    }
    if parent == "/" {
        return format!("/{child}");
    }
    format!("{}/{}", parent.trim_end_matches('/'), child)
}

/// Compute POSIX parent directory of a remote path.
pub fn parent_remote_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" {
        return "/".to_string();
    }
    match trimmed.rfind('/') {
        Some(0) => "/".to_string(),
        Some(idx) => trimmed[..idx].to_string(),
        None => ".".to_string(),
    }
}

/// Extract base filename of a POSIX remote path.
pub fn remote_file_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/";
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}
