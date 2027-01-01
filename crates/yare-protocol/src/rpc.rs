use serde::{Deserialize, Serialize};

use crate::p2p::P2pOffer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RpcEntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcRemoteEntry {
    pub name: String,
    pub path: String,
    pub kind: RpcEntryKind,
    pub size: u64,
    pub modified_epoch_secs: Option<u64>,
    pub permissions: Option<u32>,
}

/// Frames sent from Windows `yare` Client -> Cloud PC `yare-agent`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClientFrame {
    Request { id: u64, request: RpcRequest },
    PtyInput { pty_id: u64, data: Vec<u8> },
    PtyResize { pty_id: u64, cols: u32, rows: u32 },
    PtyClose { pty_id: u64 },
    Ping,
    StdioInput { proc_id: u64, data: Vec<u8> },
    StdioClose { proc_id: u64 },
    /// Background P2P candidate/NAT offer exchanged after the tunnel is already live.
    P2pOffer(P2pOffer),
    /// Drain barrier: all subsequent ClientFrames travel over the upgraded Direct QUIC streams.
    SwitchToDirect,
}

/// Frames sent from Cloud PC `yare-agent` -> Windows `yare` Client.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AgentFrame {
    Response {
        id: u64,
        result: Result<RpcResponse, String>,
    },
    PtyOutput {
        pty_id: u64,
        data: Vec<u8>,
    },
    PtyExited {
        pty_id: u64,
        exit_code: Option<u32>,
    },
    Pong,
    StdioStdout { proc_id: u64, data: Vec<u8> },
    StdioStderr { proc_id: u64, data: Vec<u8> },
    StdioExited {
        proc_id: u64,
        exit_code: Option<u32>,
    },
    /// Background P2P candidate/NAT/cert offer exchanged after the tunnel is already live.
    P2pOffer(P2pOffer),
    /// Drain barrier: all subsequent AgentFrames travel over the upgraded Direct QUIC streams.
    SwitchToDirect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RpcRequest {
    ListDir { path: String },
    Stat { path: String },
    ReadFile { path: String },
    WriteFile { path: String, data: Vec<u8> },
    CreateFile { path: String },
    CreateDir { path: String },
    Rename { from: String, to: String },
    RemoveFile { path: String },
    RemoveDir { path: String },
    ResolveHomeDir,
    OpenPty {
        cols: u32,
        rows: u32,
        cwd: Option<String>,
    },
    ExecCommand {
        command: String,
        cwd: Option<String>,
    },
    SpawnStdio {
        command: String,
        cwd: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RpcResponse {
    Ok,
    Entries(Vec<RpcRemoteEntry>),
    Entry(RpcRemoteEntry),
    Bytes(Vec<u8>),
    Path(String),
    PtyOpened { pty_id: u64 },
    ExecOutput {
        stdout: Vec<u8>,
        stderr: Vec<u8>,
        exit_status: Option<u32>,
    },
    StdioSpawned { proc_id: u64 },
}

pub fn encode_frame<T: Serialize>(value: &T) -> Result<Vec<u8>, rmp_serde::encode::Error> {
    rmp_serde::to_vec(value)
}

pub fn decode_frame<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, rmp_serde::decode::Error> {
    rmp_serde::from_slice(bytes)
}
