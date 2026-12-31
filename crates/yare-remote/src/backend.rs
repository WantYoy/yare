use anyhow::Result;
use async_trait::async_trait;

use crate::types::{ConnectionInfo, ExecOutput, PtySession, RemoteEntry};

/// Transport-agnostic remote host abstraction.
///
/// Phase 1 implements this via pure SSH2/SFTP/PTY (`SshBackend`) with zero remote deployment.
/// Phase 2 can plug in a single-binary Rust `yare-agent` backend behind this same trait
/// for remote inotify file watching, LSP proxying, and resumable sessions.
#[async_trait]
pub trait RemoteBackend: Send + Sync {
    async fn list_dir(&self, path: &str) -> Result<Vec<RemoteEntry>>;
    async fn stat(&self, path: &str) -> Result<RemoteEntry>;
    async fn read_file(&self, path: &str) -> Result<Vec<u8>>;
    async fn write_file(&self, path: &str, data: &[u8]) -> Result<()>;
    async fn create_file(&self, path: &str) -> Result<()>;
    async fn create_dir(&self, path: &str) -> Result<()>;
    async fn rename(&self, from: &str, to: &str) -> Result<()>;
    async fn remove_file(&self, path: &str) -> Result<()>;
    async fn remove_dir(&self, path: &str) -> Result<()>;
    async fn resolve_home_dir(&self) -> Result<String>;
    async fn open_pty(&self, cols: u32, rows: u32, cwd: Option<&str>) -> Result<PtySession>;
    async fn exec_command(&self, command: &str, cwd: Option<&str>) -> Result<ExecOutput>;
    fn connection_info(&self) -> ConnectionInfo;
    async fn disconnect(&self) -> Result<()>;
}
