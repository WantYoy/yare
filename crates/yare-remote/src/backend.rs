use anyhow::Result;
use async_trait::async_trait;

use crate::types::{ConnectionInfo, ExecOutput, PtySession, RemoteEntry, StdioSession};

/// Transport-agnostic remote host abstraction.
///
/// Supports both Direct SSH (`SshBackend`) and E2EE NAT Relay (`RelayBackend`).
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
    /// Spawns a long-lived binary 8-bit stdio subprocess on the remote host (no PTY echo/mangling),
    /// ideal for remote LSP servers (rust-analyzer, pyright, clangd, gopls, etc.).
    async fn spawn_stdio(&self, command: &str, cwd: Option<&str>) -> Result<StdioSession>;
    fn connection_info(&self) -> ConnectionInfo;
    async fn disconnect(&self) -> Result<()>;
}
