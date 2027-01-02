use std::path::PathBuf;

use yare_lsp::LspDiagnostic;
use yare_plugin::{OpenVsxExtension, PluginLspConfig, PluginManifest};
use yare_remote::RemoteEntry;

use crate::state::ExplorerMode;

pub enum FileTreeAction {
    SwitchMode(ExplorerMode),
    OpenLocalFolderDialog,
    AddWorkspaceFolderDialog,
    SelectWorkspaceFolder(String),
    RemoveWorkspaceFolder(String),
    OpenLocalFileDialog,
    NewUntitledFile,
    OpenConnectModal,
    ChangeRoot(String),
    RefreshDir(String),
    ExpandDir(String),
    OpenFile(RemoteEntry),
    CreateFile { parent_dir: String, path: String },
    CreateDir { parent_dir: String, path: String },
    Rename { old_path: String, new_path: String },
    Delete(RemoteEntry),
    OpenTerminalInDir(String),
}

#[derive(Debug, Clone)]
pub enum PluginRuntimeStatus {
    Running {
        scope: &'static str,
        server_name: String,
        semantic_tokens: bool,
        folding: bool,
        formatting: bool,
    },
    Starting {
        scope: &'static str,
    },
    Failed {
        scope: &'static str,
        error: String,
    },
}

pub enum PluginsPanelAction {
    Reload,
    ImportExtensionDialog,
    OpenInstalledDetail(String),
    OpenOpenVsxDetail(Box<OpenVsxExtension>),
    ToggleEnabled {
        id: String,
        enabled: bool,
    },
    RemovePlugin {
        id: String,
        manifest_path: PathBuf,
    },
    CreatePlugin(Box<PluginManifest>),
    EditManifest(PathBuf),
    RestartLsp(String),
    InstallLspServer {
        plugin_id: String,
        plugin_name: String,
        command: String,
        interactive: bool,
    },
    OpenPluginsFolder,
    ApplyTheme(Option<String>),
    SaveExtensionLsp {
        ext_root: PathBuf,
        plugin_id: String,
        lsp: Option<Box<PluginLspConfig>>,
    },
    SearchOpenVsx {
        query: String,
        category: String,
    },
    InstallOpenVsx(Box<OpenVsxExtension>),
}

pub enum ExtensionDetailAction {
    Close,
    InstallOpenVsx(Box<OpenVsxExtension>),
    ToggleEnabled {
        id: String,
        enabled: bool,
    },
    RemovePlugin {
        id: String,
        manifest_path: PathBuf,
    },
    OpenManifest(PathBuf),
    OpenDirectory(PathBuf),
    ApplyTheme(Option<String>),
    SaveLspConfig {
        ext_root: PathBuf,
        plugin_id: String,
        lsp: Option<Box<PluginLspConfig>>,
    },
    RestartLsp(String),
    ProbeEnvironment,
    CheckLspBinary(String),
    CheckUpstreamUpdate(String),
    InstallLspServer {
        plugin_id: String,
        plugin_name: String,
        command: String,
        interactive: bool,
    },
    UninstallLspSandbox {
        plugin_id: String,
        plugin_name: String,
    },
}

pub struct ProblemEntry {
    pub path: String,
    pub is_remote: bool,
    pub diagnostic: LspDiagnostic,
}

pub struct ProblemJump {
    pub path: String,
    pub is_remote: bool,
    pub line: usize,
    pub column: usize,
}
