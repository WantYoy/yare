use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sweeteditor::{
    AutoIndentMode, CodeLensItem, CurrentLineRenderMode, DiagnosticSeverity, DiagnosticSpan,
    Document, DocumentHighlight, DocumentHighlightKind, Editor, EditorOptions, FoldArrowMode,
    FoldRegion, HandleConfig, IndentGuide, InlayHint, InlayType, LinkSpan, ScrollbarConfig,
    SpanLayer, StyleSpan, TextMeasurer, TextPosition, WrapMode,
};
use tokio::runtime::Runtime;
use tokio::sync::mpsc;
use yare_lsp::{
    LspCallHierarchyItem, LspClient, LspCodeAction, LspCodeLens, LspCompletionItem,
    LspContentChange, LspDiagnostic, LspDocumentDiagnosticReport, LspDocumentHighlightKind,
    LspEvent, LspFileChangeType, LspFoldingRange, LspPosition, LspProgressKind, LspRange,
    LspRefreshKind, LspSemanticToken, LspSemanticTokensDeltaResponse, LspSeverity,
    LspTextDocumentSyncKind, LspTextEdit, LspTransport, LspWorkspaceEdit, LspWorkspaceFolder,
    apply_semantic_tokens_edits, apply_text_edits_to_string, path_to_uri, uri_to_path,
};
use yare_plugin::{
    FoldRule, GrammarEngine, LanguageConfiguration, LoadedSnippet, LspBinarySource,
    LspInstallMethod, OpenVsxExtension, PluginRegistry, ResolvedLspPlugin, TargetEnvironment,
    download_vsix, fetch_latest_lsp_version, fetch_openvsx_details, find_local_workspace_root,
    install_extension_file, install_vsix_bytes, is_newer_version, parse_dual_binary_probe_output,
    parse_remote_probe_output, remote_probe_command, remove_plugin_at, save_extension_lsp_config,
    save_plugin_manifest, search_openvsx,
};
use yare_remote::{
    ConnectCredentials, ConnectionInfo, EntryKind, HostKeyVerifier, HostProfile, MachineInfo,
    PtyEvent, RelayBackend, RemoteBackend, RemoteEntry, SshBackend, YareConfig, join_remote_path,
    list_online_machines, load_config, load_ssh_config_hosts, parent_remote_path,
    remote_file_name, save_config,
};
use yare_syntax::{
    ExternalGrammarSpec, FoldingRuleSpec, GrammarBackend, LanguageFoldingContext, SyntaxEngine,
    TokenColorRuleInput, TokenPalette, analyze_structure_with_rules,
};

use crate::actions::{
    ExtensionDetailAction, FileTreeAction, PluginRuntimeStatus, PluginsPanelAction, ProblemEntry,
};
use crate::crash::{self, CrashReport};
use crate::dialogs::{self, DialogOutcome};
use crate::host::{RepaintNotifier, TextMeasurerFactory};
use crate::local_fs;
use crate::state::{
    AppEvent, BottomPanelTab, CallHierarchyDirection, CallHierarchyState, CodeActionPopupState,
    CompletionPopupState, ConnectModalState, ConnectMode, DialogKind, EditorTab, ExplorerMode,
    ExtensionDetailState, ExtensionDetailTab, FileTreeState, FindBarState, GrammarChoice,
    HoverPopupState, LspBinaryStatus, LspKey, LspProgressEntry, LspScope, LspServerSlot,
    LspUpstreamStatus, MAX_DIRECT_OPEN_BYTES, PathPromptState, PendingGoto, PluginFormState,
    QuickRunState, ReferenceEntry, RenameModalState, SidebarView, SignatureHelpPopupState,
    SymbolOutlineState, TabSource, TerminalTab, ToastMessage, UnsavedClosePrompt, WorkspaceState,
    WorkspaceSymbolState, extract_identifier_prefix, path_is_within_root,
};
use crate::theme::WorkbenchTheme;

pub struct Workbench {
    pub rt: Runtime,
    pub notifier: Arc<dyn RepaintNotifier>,
    pub measurer_factory: Arc<dyn TextMeasurerFactory>,
    pub event_tx: mpsc::UnboundedSender<AppEvent>,
    event_rx: mpsc::UnboundedReceiver<AppEvent>,

    pub config: YareConfig,
    pub ssh_config_hosts: Vec<HostProfile>,
    pub backend: Option<Arc<dyn RemoteBackend>>,
    pub connection_info: Option<ConnectionInfo>,

    pub syntax: SyntaxEngine,
    pub token_palette: TokenPalette,
    pub active_theme: WorkbenchTheme,
    pub theme_revision: u64,
    pub explorer_mode: ExplorerMode,
    pub local_workspace: WorkspaceState,
    pub remote_workspace: WorkspaceState,
    pub local_tree: FileTreeState,
    pub remote_tree: FileTreeState,
    pub tabs: Vec<EditorTab>,
    pub active_tab: Option<usize>,
    pub next_untitled_id: u64,
    pub terminals: Vec<TerminalTab>,
    pub active_terminal: Option<usize>,
    pub next_terminal_id: u64,

    pub sidebar_visible: bool,
    pub sidebar_view: SidebarView,
    pub terminal_visible: bool,
    pub bottom_panel_tab: BottomPanelTab,
    pub settings_open: bool,
    pub connect_modal: ConnectModalState,
    pub find_bar: FindBarState,
    pub quick_run: QuickRunState,
    pub path_prompt: Option<PathPromptState>,
    pub unsaved_prompt: Option<UnsavedClosePrompt>,
    pub crash_reports: Vec<CrashReport>,
    pub crash_modal_open: bool,
    pub toast: Option<ToastMessage>,

    pub plugins_dir: Option<PathBuf>,
    pub plugins: PluginRegistry,
    pub plugin_form: PluginFormState,
    pub extension_detail: Option<ExtensionDetailState>,
    pub lsp_servers: HashMap<LspKey, LspServerSlot>,
    pub lsp_progress: HashMap<(LspKey, String), LspProgressEntry>,
    pub local_env: TargetEnvironment,
    pub remote_env: Option<TargetEnvironment>,
    pub lsp_binary_status: HashMap<LspKey, LspBinaryStatus>,
    pub lsp_upstream_status: HashMap<String, LspUpstreamStatus>,
    pub installing_lsp_plugins: HashSet<String>,
    pub pending_remote_root_probes: HashSet<(String, String)>,
    pub workspace_diagnostics: HashMap<(LspScope, String), Vec<LspDiagnostic>>,
    pub completion: CompletionPopupState,
    pub hover: HoverPopupState,
    pub signature_help: SignatureHelpPopupState,
    pub code_action: CodeActionPopupState,
    pub rename_modal: RenameModalState,
    pub symbol_outline: SymbolOutlineState,
    pub workspace_symbol: WorkspaceSymbolState,
    pub call_hierarchy: CallHierarchyState,
    pub references_title: String,
    pub references: Vec<ReferenceEntry>,
    pub pending_goto: Option<PendingGoto>,

    pub pending_editor_focus: bool,
    pub pending_terminal_focus: bool,
    pub relay_upgrade_poll_until: Option<Instant>,
}

impl Workbench {
    pub fn new(
        notifier: Arc<dyn RepaintNotifier>,
        measurer_factory: Arc<dyn TextMeasurerFactory>,
        startup_paths: Vec<PathBuf>,
    ) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("yare-remote-io")
            .enable_all()
            .build()
            .expect("failed to initialize Tokio runtime");
        let (event_tx, event_rx) = mpsc::unbounded_channel();

        let config = load_config();
        let ssh_config_hosts = load_ssh_config_hosts();
        let plugins_dir = PluginRegistry::user_plugins_dir().ok();
        let app_plugins_dir = PluginRegistry::app_plugins_dir();
        let disabled_set: HashSet<String> = config.disabled_plugins.iter().cloned().collect();
        let plugins = PluginRegistry::discover_all(
            plugins_dir.as_deref(),
            &[],
            app_plugins_dir.as_deref(),
            &disabled_set,
        );

        let mut connect_modal = ConnectModalState::default();
        if let Some(first) = config.hosts.first().or_else(|| ssh_config_hosts.first()) {
            connect_modal.form = first.clone();
            connect_modal.auth_is_password =
                matches!(first.auth, yare_remote::AuthConfig::AskPassword);
        }
        connect_modal.relay_url = config.relay.relay_url.clone();
        connect_modal.remember_relay_token = config.relay.remember_token;
        if let Some(saved_tok) = &config.relay.saved_token {
            connect_modal.relay_token = saved_tok.clone();
        }
        if !connect_modal.relay_url.is_empty() && config.hosts.is_empty() {
            connect_modal.mode = ConnectMode::RelayTunnel;
        }

        let mut wb = Self {
            rt,
            notifier,
            measurer_factory,
            event_tx,
            event_rx,
            config,
            ssh_config_hosts,
            backend: None,
            connection_info: None,
            syntax: SyntaxEngine::new(),
            token_palette: TokenPalette::neutral_fallback(),
            active_theme: WorkbenchTheme::default_neutral(),
            theme_revision: 0,
            explorer_mode: ExplorerMode::Local,
            local_workspace: WorkspaceState::default(),
            remote_workspace: WorkspaceState::default(),
            local_tree: FileTreeState::default(),
            remote_tree: FileTreeState::default(),
            tabs: Vec::new(),
            active_tab: None,
            next_untitled_id: 1,
            terminals: Vec::new(),
            active_terminal: None,
            next_terminal_id: 1,
            sidebar_visible: true,
            sidebar_view: SidebarView::Explorer,
            terminal_visible: false,
            bottom_panel_tab: BottomPanelTab::Terminal,
            settings_open: false,
            connect_modal,
            find_bar: FindBarState::default(),
            quick_run: QuickRunState::default(),
            path_prompt: None,
            unsaved_prompt: None,
            crash_reports: Vec::new(),
            crash_modal_open: false,
            toast: None,
            plugins_dir,
            plugins,
            plugin_form: PluginFormState::default(),
            extension_detail: None,
            lsp_servers: HashMap::new(),
            lsp_progress: HashMap::new(),
            local_env: TargetEnvironment::local_current(),
            remote_env: None,
            lsp_binary_status: HashMap::new(),
            lsp_upstream_status: HashMap::new(),
            installing_lsp_plugins: HashSet::new(),
            pending_remote_root_probes: HashSet::new(),
            workspace_diagnostics: HashMap::new(),
            completion: CompletionPopupState::default(),
            hover: HoverPopupState::default(),
            signature_help: SignatureHelpPopupState::default(),
            code_action: CodeActionPopupState::default(),
            rename_modal: RenameModalState::default(),
            symbol_outline: SymbolOutlineState::default(),
            workspace_symbol: WorkspaceSymbolState::default(),
            call_hierarchy: CallHierarchyState::default(),
            references_title: String::new(),
            references: Vec::new(),
            pending_goto: None,
            pending_editor_focus: false,
            pending_terminal_focus: false,
            relay_upgrade_poll_until: None,
        };

        wb.sync_syntax_and_theme();
        wb.spawn_all_lsp_binary_checks(LspScope::Local);
        wb.spawn_startup_lsp_update_checks();

        for path in startup_paths {
            wb.open_local_path_auto(&path);
        }

        wb
    }

    pub fn goto_symbol_in_active_tab(&mut self, line: usize, col: usize) {
        if let Some(active_idx) = self.active_tab
            && let Some(tab) = self.tabs.get_mut(active_idx)
        {
            let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
            let _ = tab.editor.goto_position(line, col, &mut measurer);
            tab.ensure_cursor_comfort = true;
            tab.render_model = None;
        }
    }

    pub fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.toast = Some(ToastMessage {
            text: text.into(),
            is_error,
            created_at: Instant::now(),
        });
    }

    pub fn active_local_dir_hint(&self) -> Option<PathBuf> {
        if let Some(tab) = self.active_tab.and_then(|i| self.tabs.get(i))
            && let TabSource::Local(p) = &tab.source
            && let Some(parent) = p.parent()
        {
            return Some(parent.to_path_buf());
        }
        if !self.local_tree.root_dir.is_empty() {
            return Some(PathBuf::from(&self.local_tree.root_dir));
        }
        std::env::current_dir().ok()
    }

    pub fn spawn_file_dialog(&mut self, kind: DialogKind) {
        let start_dir = self.active_local_dir_hint();
        let suggested_name = match kind {
            DialogKind::SaveAs { tab_index } => self
                .tabs
                .get(tab_index)
                .map(|t| t.title.clone())
                .unwrap_or_else(|| "untitled.txt".to_string()),
            _ => String::new(),
        };
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn_blocking(move || {
            let outcome = match kind {
                DialogKind::OpenFile => dialogs::pick_open_file(start_dir.as_deref()),
                DialogKind::OpenFolder | DialogKind::AddWorkspaceFolder => {
                    dialogs::pick_open_folder(start_dir.as_deref())
                }
                DialogKind::SaveAs { .. } => {
                    dialogs::pick_save_file(start_dir.as_deref(), &suggested_name)
                }
                DialogKind::ImportExtension => dialogs::pick_extension_file(start_dir.as_deref()),
            };
            let _ = tx.send(AppEvent::DialogFinished { kind, outcome });
            ctx.request_repaint();
        });
    }

    pub fn open_local_path_auto(&mut self, path: &Path) {
        if path.is_dir() {
            self.open_local_folder(path.to_path_buf());
        } else if path.is_file() {
            if path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                e.eq_ignore_ascii_case("vsix") || e.eq_ignore_ascii_case("yare")
            }) {
                self.import_local_extension(path.to_path_buf());
            } else {
                self.open_local_file(path.to_path_buf());
            }
        } else if !path.as_os_str().is_empty() {
            // Allow `yare newfile.txt` from CLI to open a new local buffer pointing to that path
            self.create_editor_tab(
                TabSource::Local(path.to_path_buf()),
                String::new(),
                true,
            );
        }
    }

    pub fn import_local_extension(&mut self, path: PathBuf) {
        let Some(dir) = self.plugins_dir.clone() else {
            self.show_toast("Unable to resolve platform plugins directory", true);
            return;
        };
        let pkg_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("pkg")
            .to_ascii_lowercase();
        match install_extension_file(&dir, &path) {
            Ok((manifest, _)) => {
                self.config.disabled_plugins.retain(|d| d != &manifest.id);
                let first_theme = manifest.themes.first().map(|t| t.id.clone());
                let auto_applied = if self.config.active_theme.is_none() && first_theme.is_some() {
                    self.config.active_theme = first_theme;
                    true
                } else {
                    false
                };
                let _ = save_config(&self.config);
                self.reload_plugins();
                let mut parts = Vec::new();
                if !manifest.themes.is_empty() {
                    parts.push(format!("{} theme(s)", manifest.themes.len()));
                }
                let sl_n = manifest
                    .grammars
                    .iter()
                    .filter(|g| g.engine == GrammarEngine::SweetLine)
                    .count();
                let tm_n = manifest
                    .grammars
                    .iter()
                    .filter(|g| g.engine == GrammarEngine::TextMate)
                    .count();
                if sl_n > 0 {
                    parts.push(format!("{sl_n} SweetLine"));
                }
                if tm_n > 0 {
                    parts.push(format!("{tm_n} TextMate"));
                }
                if !manifest.snippets.is_empty() {
                    parts.push(format!("{} snippet(s)", manifest.snippets.len()));
                }
                if manifest.lsp.is_some() {
                    parts.push("LSP".to_string());
                }
                let detail = if parts.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", parts.join(", "))
                };
                let applied_note = if auto_applied { " — theme applied" } else { "" };
                self.show_toast(
                    format!(
                        "Imported .{pkg_ext} `{}`{detail}{applied_note}",
                        manifest.name
                    ),
                    false,
                );
            }
            Err(err) => {
                self.show_toast(format!("Failed to import .{pkg_ext}: {err:#}"), true);
            }
        }
    }

    pub fn open_local_folder(&mut self, dir: PathBuf) {
        let canonical = std::fs::canonicalize(&dir).unwrap_or(dir);
        let dir_str = canonical.to_string_lossy().into_owned();
        match local_fs::list_local_dir(&canonical) {
            Ok(entries) => {
                let old_folders = self.local_workspace.folders.clone();
                self.local_workspace.set_single_root(dir_str.clone());
                self.local_tree = FileTreeState {
                    root_dir: dir_str.clone(),
                    root_input: dir_str.clone(),
                    ..Default::default()
                };
                self.local_tree.expanded.insert(dir_str.clone());
                self.local_tree.children.insert(dir_str.clone(), entries);
                self.explorer_mode = ExplorerMode::Local;
                self.sidebar_visible = true;
                self.sidebar_view = SidebarView::Explorer;
                self.config.record_recent_workspace(&dir_str);
                let _ = save_config(&self.config);
                self.reload_plugins();
                let new_folders = self.local_workspace.folders.clone();
                self.reconcile_lsp_for_workspace_change(
                    LspScope::Local,
                    &old_folders,
                    &new_folders,
                );
                self.show_toast(format!("Opened workspace {dir_str}"), false);
            }
            Err(err) => {
                self.show_toast(format!("{err:#}"), true);
            }
        }
    }

    pub fn add_local_workspace_folder(&mut self, dir: PathBuf) {
        if self.local_workspace.is_empty() {
            self.open_local_folder(dir);
            return;
        }
        let canonical = std::fs::canonicalize(&dir).unwrap_or(dir);
        let dir_str = canonical.to_string_lossy().into_owned();
        match local_fs::list_local_dir(&canonical) {
            Ok(entries) => {
                let old_folders = self.local_workspace.folders.clone();
                let added = self.local_workspace.add_folder(dir_str.clone());
                self.local_tree.root_dir = dir_str.clone();
                self.local_tree.root_input = dir_str.clone();
                self.local_tree.expanded.insert(dir_str.clone());
                self.local_tree.children.insert(dir_str.clone(), entries);
                self.explorer_mode = ExplorerMode::Local;
                self.sidebar_visible = true;
                self.sidebar_view = SidebarView::Explorer;
                if added {
                    self.reload_plugins();
                    let new_folders = self.local_workspace.folders.clone();
                    self.reconcile_lsp_for_workspace_change(
                        LspScope::Local,
                        &old_folders,
                        &new_folders,
                    );
                    self.show_toast(format!("Added folder to workspace: {dir_str}"), false);
                } else {
                    self.show_toast(format!("Switched explorer to workspace folder: {dir_str}"), false);
                }
            }
            Err(err) => {
                self.show_toast(format!("{err:#}"), true);
            }
        }
    }

    pub fn select_local_workspace_folder(&mut self, dir_str: String) {
        let path = PathBuf::from(&dir_str);
        match local_fs::list_local_dir(&path) {
            Ok(entries) => {
                self.local_tree.root_dir = dir_str.clone();
                self.local_tree.root_input = dir_str.clone();
                self.local_tree.expanded.insert(dir_str.clone());
                self.local_tree.children.insert(dir_str, entries);
            }
            Err(err) => self.show_toast(format!("{err:#}"), true),
        }
    }

    pub fn remove_local_workspace_folder(&mut self, dir_str: String) {
        let old_folders = self.local_workspace.folders.clone();
        if !self.local_workspace.remove_folder(&dir_str) {
            return;
        }
        if self.local_workspace.is_empty() {
            self.local_tree = FileTreeState::default();
            self.reload_plugins();
            self.reconcile_lsp_for_workspace_change(LspScope::Local, &old_folders, &[]);
            self.show_toast("Closed workspace", false);
            return;
        }
        if self.local_tree.root_dir == dir_str
            && let Some(first) = self.local_workspace.primary_root().map(String::from)
        {
            self.select_local_workspace_folder(first);
        }
        self.reload_plugins();
        let new_folders = self.local_workspace.folders.clone();
        self.reconcile_lsp_for_workspace_change(LspScope::Local, &old_folders, &new_folders);
        self.show_toast(format!("Removed `{dir_str}` from workspace"), false);
    }

    pub fn close_local_workspace(&mut self) {
        if self.local_workspace.is_empty() {
            return;
        }
        let old_folders = self.local_workspace.folders.clone();
        self.local_workspace.close();
        self.local_tree = FileTreeState::default();
        self.reload_plugins();
        self.reconcile_lsp_for_workspace_change(LspScope::Local, &old_folders, &[]);
        self.show_toast("Closed local workspace", false);
    }

    pub fn set_remote_workspace_root(&mut self, new_root: String) {
        let trimmed = new_root.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let old_folders = self.remote_workspace.folders.clone();
        self.remote_workspace.set_single_root(trimmed.clone());
        self.remote_tree.root_dir = trimmed.clone();
        self.remote_tree.root_input = trimmed.clone();
        self.remote_tree.expanded.clear();
        self.remote_tree.expanded.insert(trimmed.clone());
        self.request_list_remote_dir(trimmed.clone());
        let new_folders = self.remote_workspace.folders.clone();
        self.reconcile_lsp_for_workspace_change(LspScope::Remote, &old_folders, &new_folders);
        self.show_toast(format!("Remote workspace set to {trimmed}"), false);
    }

    pub fn open_active_file_as_workspace(&mut self) {
        let Some(tab) = self.active_tab.and_then(|i| self.tabs.get(i)) else {
            return;
        };
        let markers = self
            .plugins
            .resolve_lsp_for_path(&tab.path)
            .map(|p| (p.plugin_id, p.root_markers));
        match tab.source.clone() {
            TabSource::Local(p) => {
                let detected = markers
                    .as_ref()
                    .and_then(|(_, m)| find_local_workspace_root(&p, m));
                let root = detected
                    .or_else(|| p.parent().map(Path::to_path_buf))
                    .unwrap_or_else(|| PathBuf::from("."));
                self.open_local_folder(root);
            }
            TabSource::Remote(p) => {
                if let Some((plugin_id, m)) = markers
                    && !m.is_empty()
                    && self.backend.is_some()
                {
                    self.spawn_remote_project_root_probe(p, plugin_id, m, true);
                } else {
                    let parent = parent_remote_path(&p);
                    self.set_remote_workspace_root(parent);
                }
            }
            TabSource::Untitled { .. } => {}
        }
    }

    pub fn refresh_local_dir(&mut self, dir_str: &str) {
        let path = Path::new(dir_str);
        match local_fs::list_local_dir(path) {
            Ok(entries) => {
                self.local_tree
                    .children
                    .insert(dir_str.to_string(), entries);
            }
            Err(err) => {
                self.show_toast(format!("{err:#}"), true);
            }
        }
    }

    pub fn open_local_file(&mut self, path: PathBuf) {
        let canonical = std::fs::canonicalize(&path).unwrap_or(path);
        if let Some(existing_idx) = self
            .tabs
            .iter()
            .position(|t| matches!(&t.source, TabSource::Local(p) if p == &canonical))
        {
            self.extension_detail = None;
            self.active_tab = Some(existing_idx);
            self.pending_editor_focus = true;
            return;
        }

        if let Ok(meta) = std::fs::metadata(&canonical)
            && meta.len() > MAX_DIRECT_OPEN_BYTES
        {
            self.show_toast(
                format!(
                    "Skipped `{}` ({:.1} MiB exceeds 10 MiB direct-open limit)",
                    local_fs::local_file_name(&canonical),
                    meta.len() as f64 / (1024.0 * 1024.0)
                ),
                true,
            );
            return;
        }

        match std::fs::read(&canonical) {
            Ok(bytes) => {
                if bytes.iter().take(4096).any(|&b| b == 0) {
                    self.show_toast(
                        format!(
                            "Cannot open `{}`: binary file detected.",
                            local_fs::local_file_name(&canonical)
                        ),
                        true,
                    );
                    return;
                }
                let content = String::from_utf8_lossy(&bytes).into_owned();
                self.create_editor_tab(TabSource::Local(canonical), content, false);
            }
            Err(err) => {
                self.show_toast(format!("Failed to open `{}`: {err}", canonical.display()), true);
            }
        }
    }

    pub fn create_untitled_tab(&mut self) {
        let index = self.next_untitled_id;
        self.next_untitled_id += 1;
        self.create_editor_tab(TabSource::Untitled { index }, String::new(), false);
    }

    pub fn save_tab_to_local_path(&mut self, tab_idx: usize, dest: PathBuf) {
        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return;
        };
        let Some(doc) = tab.editor.document() else {
            return;
        };
        let content = doc.text_utf8();
        if let Some(parent) = dest.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&dest, content.as_bytes()) {
            Ok(()) => {
                let path_str = dest.to_string_lossy().into_owned();
                let title = local_fs::local_file_name(&dest);
                let resolved_lang = self.plugins.resolve_language_for_path(&path_str);
                let new_uri = path_to_uri(&path_str, false);
                let uri_changed = tab.lsp_uri.as_deref() != Some(new_uri.as_str());
                tab.source = TabSource::Local(dest.clone());
                tab.path = path_str.clone();
                tab.title = title;
                tab.language_id = resolved_lang.as_ref().map(|l| l.id.clone());
                tab.language_name = resolved_lang
                    .as_ref()
                    .map(|l| l.display_name.clone())
                    .unwrap_or_else(|| "Plain Text".to_string());
                apply_language_config_to_editor(&mut tab.editor, resolved_lang.as_ref());
                tab.dirty = false;
                tab.saving = false;
                tab.needs_highlight = true;
                tab.lsp_uri = Some(new_uri);
                if uri_changed {
                    tab.lsp_opened = false;
                    tab.lsp_folding_active = false;
                    tab.lsp_diagnostic_result_id = None;
                    tab.pending_lsp_changes.clear();
                    tab.lsp_force_full_sync = false;
                    let _ = tab.editor.clear_highlights_layer(SpanLayer::Semantic);
                }

                let parent_dir = local_fs::parent_local_path(&path_str);
                if self.local_tree.children.contains_key(&parent_dir) {
                    self.refresh_local_dir(&parent_dir);
                }
                self.resolve_tab_highlighter(tab_idx);
                self.notify_lsp_saved(tab_idx);
                self.notify_lsp_watched_files(
                    LspScope::Local,
                    &[(path_to_uri(&path_str, false), LspFileChangeType::Changed)],
                );
                self.ensure_lsp_for_tab(tab_idx);
                let is_plugin_manifest = dest
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| {
                        n.eq_ignore_ascii_case("plugin.toml")
                            || n.eq_ignore_ascii_case("package.json")
                            || n.eq_ignore_ascii_case("yare-lsp.toml")
                    })
                    || self
                        .plugins_dir
                        .as_ref()
                        .is_some_and(|dir| dest.starts_with(dir));
                if is_plugin_manifest {
                    self.reload_plugins();
                    self.show_toast(format!("Saved {path_str} & reloaded extensions"), false);
                } else {
                    self.show_toast(format!("Saved {path_str}"), false);
                }
            }
            Err(err) => {
                self.show_toast(format!("Save failed (`{}`): {err}", dest.display()), true);
            }
        }
    }

    pub fn start_connect(&mut self, profile: HostProfile, credentials: ConnectCredentials) {
        self.connect_modal.connecting = true;
        self.connect_modal.error = None;

        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        let verifier_tx = tx.clone();
        let verifier_ctx = ctx.clone();

        let verifier: HostKeyVerifier = Arc::new(move |prompt| {
            let _ = verifier_tx.send(AppEvent::HostKeyPrompt(prompt));
            verifier_ctx.request_repaint();
        });

        self.rt.spawn(async move {
            match SshBackend::connect(&profile, &credentials, Some(verifier)).await {
                Ok(ssh_backend) => {
                    let info = ssh_backend.connection_info();
                    let backend: Arc<dyn RemoteBackend> = Arc::new(ssh_backend);
                    let root_entries = backend.list_dir(&info.root_dir).await.unwrap_or_default();
                    let _ = tx.send(AppEvent::Connected {
                        backend,
                        info,
                        root_entries,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::ConnectFailed(format!("{err:#}")));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn fetch_relay_machines(&mut self, relay_url: String, token: String, remember_token: bool) {
        self.connect_modal.fetching_machines = true;
        self.connect_modal.relay_error = None;
        self.persist_relay_prefs(&relay_url, &token, remember_token, None);

        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            match list_online_machines(&relay_url, &token).await {
                Ok(list) => {
                    let _ = tx.send(AppEvent::RelayMachinesLoaded(list));
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::RelayMachinesFailed(format!("{err:#}")));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn start_connect_relay(
        &mut self,
        relay_url: String,
        token: String,
        remember_token: bool,
        machine: MachineInfo,
        override_root: String,
    ) {
        self.connect_modal.connecting = true;
        self.connect_modal.relay_error = None;
        self.persist_relay_prefs(&relay_url, &token, remember_token, Some(&machine.id));

        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let root_opt = if override_root.is_empty() {
                None
            } else {
                Some(override_root.as_str())
            };
            match RelayBackend::connect(&relay_url, &token, &machine, root_opt).await {
                Ok(relay_backend) => {
                    let info = relay_backend.connection_info();
                    let backend: Arc<dyn RemoteBackend> = Arc::new(relay_backend);
                    let root_entries = backend.list_dir(&info.root_dir).await.unwrap_or_default();
                    let _ = tx.send(AppEvent::Connected {
                        backend,
                        info,
                        root_entries,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::ConnectFailed(format!("{err:#}")));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn persist_relay_prefs(
        &mut self,
        relay_url: &str,
        token: &str,
        remember_token: bool,
        machine_id: Option<&str>,
    ) {
        self.config.relay.relay_url = relay_url.to_string();
        self.config.relay.remember_token = remember_token;
        self.config.relay.saved_token = if remember_token {
            Some(token.to_string())
        } else {
            None
        };
        if let Some(id) = machine_id {
            self.config.relay.last_machine_id = id.to_string();
        }
        let _ = save_config(&self.config);
    }

    pub fn disconnect(&mut self) {
        self.shutdown_lsp_scope(LspScope::Remote);
        self.workspace_diagnostics
            .retain(|(scope, _), _| *scope != LspScope::Remote);
        for term in &self.terminals {
            term.writer.close();
        }
        self.terminals.clear();
        self.active_terminal = None;
        // Close only Remote tabs on disconnect; keep Local and Untitled tabs open!
        self.tabs.retain(|t| !t.source.is_remote());
        if self.tabs.is_empty() {
            self.active_tab = None;
        } else if let Some(idx) = self.active_tab {
            self.active_tab = Some(idx.min(self.tabs.len() - 1));
        }
        self.remote_workspace.close();
        self.pending_remote_root_probes.clear();
        self.remote_env = None;
        self.lsp_binary_status
            .retain(|(scope, _), _| *scope != LspScope::Remote);
        self.remote_tree = FileTreeState::default();
        self.explorer_mode = ExplorerMode::Local;
        self.connection_info = None;
        self.relay_upgrade_poll_until = None;

        if let Some(backend) = self.backend.take() {
            let tx = self.event_tx.clone();
            let ctx = self.notifier.clone();
            self.rt.spawn(async move {
                let _ = backend.disconnect().await;
                let _ = tx.send(AppEvent::Disconnected);
                ctx.request_repaint();
            });
        }
    }

    pub fn request_list_remote_dir(&mut self, path: String) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        self.remote_tree.loading.insert(path.clone());
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            match backend.list_dir(&path).await {
                Ok(entries) => {
                    let _ = tx.send(AppEvent::DirListed { path, entries });
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::DirListFailed {
                        path,
                        error: format!("{err:#}"),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn request_open_remote_file(&mut self, entry: RemoteEntry) {
        if let Some(existing_idx) = self
            .tabs
            .iter()
            .position(|t| matches!(&t.source, TabSource::Remote(p) if p == &entry.path))
        {
            self.active_tab = Some(existing_idx);
            self.pending_editor_focus = true;
            return;
        }
        if self.remote_tree.loading_files.contains(&entry.path) {
            self.show_toast(format!("Still opening `{}`...", entry.name), false);
            return;
        }
        if entry.size > MAX_DIRECT_OPEN_BYTES {
            self.show_toast(
                format!(
                    "Skipped `{}` ({:.1} MiB exceeds 10 MiB direct-open safety limit)",
                    entry.name,
                    entry.size as f64 / (1024.0 * 1024.0)
                ),
                true,
            );
            return;
        }

        let Some(backend) = self.backend.clone() else {
            return;
        };
        let path = entry.path;
        let name = entry.name;
        self.remote_tree.loading_files.insert(path.clone());
        self.show_toast(format!("Opening `{name}`..."), false);
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            match backend.read_file(&path).await {
                Ok(bytes) => {
                    if bytes.iter().take(4096).any(|&b| b == 0) {
                        let _ = tx.send(AppEvent::FileLoadFailed {
                            path,
                            error: "Binary file detected; text editor only opens UTF-8 source files."
                                .to_string(),
                        });
                    } else {
                        let content = String::from_utf8_lossy(&bytes).into_owned();
                        let _ = tx.send(AppEvent::FileLoaded { path, content });
                    }
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::FileLoadFailed {
                        path,
                        error: format!("{err:#}"),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn request_save_tab(&mut self, tab_idx: usize) {
        let Some(source) = self.tabs.get(tab_idx).map(|t| t.source.clone()) else {
            return;
        };
        match source {
            TabSource::Untitled { .. } => {
                self.spawn_file_dialog(DialogKind::SaveAs { tab_index: tab_idx });
            }
            TabSource::Local(path) => {
                self.save_tab_to_local_path(tab_idx, path);
            }
            TabSource::Remote(path) => {
                let Some(backend) = self.backend.clone() else {
                    self.show_toast("Remote host disconnected; use Save As to save locally", true);
                    return;
                };
                let Some(tab) = self.tabs.get_mut(tab_idx) else {
                    return;
                };
                let Some(doc) = tab.editor.document() else {
                    return;
                };
                let content = doc.text_utf8().into_bytes();
                tab.saving = true;

                let tx = self.event_tx.clone();
                let ctx = self.notifier.clone();
                self.rt.spawn(async move {
                    match backend.write_file(&path, &content).await {
                        Ok(()) => {
                            let _ = tx.send(AppEvent::FileSaved { path });
                        }
                        Err(err) => {
                            let _ = tx.send(AppEvent::FileSaveFailed {
                                path,
                                error: format!("{err:#}"),
                            });
                        }
                    }
                    ctx.request_repaint();
                });
            }
        }
    }

    pub fn spawn_terminal(&mut self, cwd: Option<String>, initial_command: Option<String>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let id = self.next_terminal_id;
        self.next_terminal_id += 1;
        let title = format!("Shell #{id}");
        self.terminal_visible = true;

        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            match backend.open_pty(100, 24, cwd.as_deref()).await {
                Ok(mut pty) => {
                    let writer = pty.writer.clone();
                    let _ = tx.send(AppEvent::TerminalOpened {
                        id,
                        title,
                        writer,
                        initial_command,
                    });
                    ctx.request_repaint();

                    while let Some(ev) = pty.events.recv().await {
                        match ev {
                            PtyEvent::Output(bytes) => {
                                let _ = tx.send(AppEvent::TerminalOutput { id, bytes });
                            }
                            PtyEvent::Exited(code) => {
                                let _ = tx.send(AppEvent::TerminalExited {
                                    id,
                                    exit_code: code,
                                });
                                ctx.request_repaint();
                                break;
                            }
                        }
                        ctx.request_repaint();
                    }
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::TerminalError(format!("{err:#}")));
                    ctx.request_repaint();
                }
            }
        });
    }

    pub fn run_command_in_terminal(&mut self, cmd: String) {
        self.terminal_visible = true;
        if let Some(active_idx) = self.active_terminal
            && let Some(term) = self.terminals.get_mut(active_idx)
            && !term.exited
        {
            let line = format!("{cmd}\r");
            let _ = term.writer.write_bytes(line.into_bytes());
            self.pending_terminal_focus = true;
            self.notifier.request_repaint();
            return;
        }
        let root = if self.remote_tree.root_dir.is_empty() {
            None
        } else {
            Some(self.remote_tree.root_dir.clone())
        };
        self.spawn_terminal(root, Some(cmd));
    }

    pub fn create_editor_tab(&mut self, source: TabSource, content: String, initial_dirty: bool) {
        self.extension_detail = None;
        let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
        let mut editor = Editor::new(&EditorOptions::default(), &mut measurer);
        let _ = editor.set_render_colors(&self.active_theme.editor_render_colors());
        let _ = editor.set_range_effect_styles(&self.active_theme.editor_range_effect_styles());
        let _ = editor.set_tab_size(i32::from(self.config.editor.tab_size), &mut measurer);
        let _ = editor.set_insert_spaces(self.config.editor.insert_spaces);
        let _ = editor.set_auto_indent_mode(AutoIndentMode::KeepIndent);
        let _ = editor.set_backspace_unindent(true);
        let _ = editor.set_gutter_sticky(true);
        let _ = editor.set_gutter_visible(true);
        let _ = editor.set_show_split_line(true);
        let _ = editor.set_content_start_padding(10.0);
        let _ = editor.set_line_spacing(4.0, 1.0);
        let _ = editor.set_current_line_render_mode(CurrentLineRenderMode::Background);
        let _ = editor.set_fold_arrow_mode(FoldArrowMode::Auto);
        let _ = editor.set_wrap_mode(
            if self.config.editor.wrap_lines {
                WrapMode::WordBreak
            } else {
                WrapMode::None
            },
            &mut measurer,
        );
        let _ = editor.set_handle_config(&HandleConfig::disabled());
        let _ = editor.set_scrollbar_config(&ScrollbarConfig {
            thickness: 9.0,
            min_thumb: 28.0,
            thumb_hit_padding: 3.0,
            ..ScrollbarConfig::default()
        });
        let _ = editor.set_bracket_pairs(&[('(', ')'), ('[', ']'), ('{', '}')]);
        let _ = editor.set_auto_closing_pairs(&[
            ('(', ')'),
            ('[', ']'),
            ('{', '}'),
            ('"', '"'),
            ('\'', '\''),
        ]);
        let mut combined_styles = self.token_palette.sweeteditor_styles().to_vec();
        combined_styles.extend_from_slice(self.syntax.extra_text_styles());
        let _ = editor.register_batch_text_styles(&combined_styles);

        let doc = Document::from_utf8(&content);
        let _ = editor.set_document(doc, &mut measurer);

        let path = source.display_path();
        let title = match &source {
            TabSource::Untitled { index } => format!("Untitled-{index}"),
            TabSource::Local(p) => local_fs::local_file_name(p),
            TabSource::Remote(p) => remote_file_name(p).to_string(),
        };
        let resolved_lang = match &source {
            TabSource::Untitled { .. } => None,
            TabSource::Local(_) | TabSource::Remote(_) => {
                self.plugins.resolve_language_for_path(&path)
            }
        };
        apply_language_config_to_editor(&mut editor, resolved_lang.as_ref());
        let language_id = resolved_lang.as_ref().map(|l| l.id.clone());
        let lang_fold_ctx = resolved_lang
            .as_ref()
            .and_then(|l| l.configuration.as_ref())
            .map(to_language_folding_context);
        let fold_specs = language_id
            .as_deref()
            .map(|lang_id| to_folding_rule_specs(&self.plugins.folding_rules_for_language(lang_id)))
            .unwrap_or_default();
        let structure = crash::run_guarded(format!("code folding ({path})"), || {
            analyze_structure_with_rules(
                &content,
                usize::from(self.config.editor.tab_size),
                lang_fold_ctx.as_ref(),
                &fold_specs,
            )
        })
        .unwrap_or_default();
        if !structure.fold_regions.is_empty() {
            let _ = editor.set_fold_regions(&structure.fold_regions);
        }
        if !structure.indent_guides.is_empty() {
            let _ = editor.set_indent_guides(&structure.indent_guides);
        }
        let language_name = resolved_lang
            .as_ref()
            .map(|l| l.display_name.clone())
            .unwrap_or_else(|| "Plain Text".to_string());

        let lsp_uri = match &source {
            TabSource::Untitled { .. } => None,
            TabSource::Local(_) => Some(path_to_uri(&path, false)),
            TabSource::Remote(_) => Some(path_to_uri(&path, true)),
        };

        let is_remote = source.is_remote();
        let scope = if is_remote {
            LspScope::Remote
        } else {
            LspScope::Local
        };
        let initial_diags = self
            .workspace_diagnostics
            .get(&(scope, path.clone()))
            .cloned()
            .unwrap_or_default();

        let mut tab = EditorTab {
            source,
            path: path.clone(),
            title,
            language_id,
            language_name,
            active_grammar_id: None,
            active_grammar_engine: None,
            active_grammar_label: String::new(),
            grammar_candidates: Vec::new(),
            grammar_conflict_unresolved: false,
            sweetline_session: None,
            sweetline_viewport_dirty: false,
            sweetline_last_viewport: None,
            pending_text_changes: Vec::new(),
            pending_lsp_changes: Vec::new(),
            lsp_force_full_sync: false,
            editor,
            render_model: None,
            dirty: initial_dirty,
            saving: false,
            needs_highlight: false,
            last_edit_at: None,
            last_viewport: (0, 0),
            ime_preedit: String::new(),
            cursor_blink_epoch: Instant::now(),
            ensure_cursor_comfort: false,
            lsp_uri,
            lsp_version: 1,
            lsp_opened: false,
            lsp_dirty_sync: false,
            lsp_folding_active: false,
            lsp_diagnostic_result_id: None,
            last_lsp_edit_at: None,
            last_highlight_cursor: None,
            highlight_pending_since: None,
            diagnostics: initial_diags,
            code_lenses: Vec::new(),
            lsp_semantic_result_id: None,
            lsp_semantic_raw_data: Vec::new(),
            lsp_inlay_hints: Vec::new(),
            lsp_document_colors: Vec::new(),
            lsp_viewport_enhancements_range: None,
            selection_range_chain: Vec::new(),
            selection_range_idx: 0,
            mouse_primary_down: false,
        };
        apply_diagnostics_to_tab(&mut tab);

        // If a cross-file Go-to-Definition or Problems jump was waiting for this file, land on target
        if let Some(pending) = &self.pending_goto
            && pending.is_remote == is_remote
            && paths_equivalent(&pending.path, &path, is_remote)
        {
            let target_line = pending.line;
            let target_col = pending.column;
            let _ = tab.editor.goto_position(target_line, target_col, &mut measurer);
            tab.ensure_cursor_comfort = true;
            tab.render_model = None;
            self.pending_goto = None;
        }

        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_tab = Some(new_idx);
        self.pending_editor_focus = true;
        self.resolve_tab_highlighter(new_idx);
        self.ensure_lsp_for_tab(new_idx);
    }

    pub fn drain_events(&mut self) {
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                AppEvent::DialogFinished { kind, outcome } => match outcome {
                    DialogOutcome::Selected(path) => match kind {
                        DialogKind::OpenFile => self.open_local_file(path),
                        DialogKind::OpenFolder => self.open_local_folder(path),
                        DialogKind::AddWorkspaceFolder => self.add_local_workspace_folder(path),
                        DialogKind::SaveAs { tab_index } => {
                            self.save_tab_to_local_path(tab_index, path);
                        }
                        DialogKind::ImportExtension => self.import_local_extension(path),
                    },
                    DialogOutcome::Cancelled => {}
                    DialogOutcome::Unavailable => {
                        let default_input = match kind {
                            DialogKind::SaveAs { tab_index } => {
                                let name = self
                                    .tabs
                                    .get(tab_index)
                                    .map(|t| t.title.clone())
                                    .unwrap_or_else(|| "untitled.txt".to_string());
                                self.active_local_dir_hint()
                                    .map(|d| d.join(&name).to_string_lossy().into_owned())
                                    .unwrap_or(name)
                            }
                            DialogKind::OpenFile
                            | DialogKind::OpenFolder
                            | DialogKind::AddWorkspaceFolder
                            | DialogKind::ImportExtension => self
                                .active_local_dir_hint()
                                .map(|d| d.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        };
                        self.path_prompt = Some(PathPromptState {
                            kind,
                            input: default_input,
                            request_focus: true,
                        });
                    }
                },
                AppEvent::HostKeyPrompt(prompt) => {
                    self.connect_modal.pending_host_key = Some(prompt);
                }
                AppEvent::RelayMachinesLoaded(list) => {
                    self.connect_modal.fetching_machines = false;
                    self.connect_modal.relay_error = None;
                    self.connect_modal.relay_machines = list;
                }
                AppEvent::RelayMachinesFailed(err) => {
                    self.connect_modal.fetching_machines = false;
                    self.connect_modal.relay_error = Some(err);
                }
                AppEvent::Connected {
                    backend,
                    info,
                    root_entries,
                } => {
                    let root = info.root_dir.clone();
                    self.backend = Some(backend);
                    self.connection_info = Some(info.clone());
                    self.relay_upgrade_poll_until = if info.label.starts_with("⇄ Relay:") {
                        Some(Instant::now() + Duration::from_secs(6))
                    } else {
                        None
                    };
                    self.connect_modal.connecting = false;
                    self.connect_modal.open = false;
                    self.connect_modal.error = None;
                    self.connect_modal.relay_error = None;
                    self.connect_modal.password_buf.clear();
                    self.connect_modal.passphrase_buf.clear();

                    self.remote_workspace.set_single_root(root.clone());
                    self.remote_tree = FileTreeState {
                        root_dir: root.clone(),
                        root_input: root.clone(),
                        ..Default::default()
                    };
                    self.remote_tree.expanded.insert(root.clone());
                    self.remote_tree.children.insert(root.clone(), root_entries);
                    self.explorer_mode = ExplorerMode::Remote;
                    self.sidebar_visible = true;
                    self.remote_env = Some(TargetEnvironment::default_remote(
                        info.remote_os.as_deref(),
                        info.remote_arch.as_deref(),
                    ));
                    self.lsp_binary_status
                        .retain(|(scope, _), _| *scope != LspScope::Remote);
                    self.spawn_remote_env_probe();
                    self.show_toast(format!("Connected to {}", info.label), false);

                    // Auto-launch an interactive remote shell ready to build/run code!
                    self.spawn_terminal(Some(root), None);
                }
                AppEvent::ConnectFailed(err) => {
                    self.connect_modal.connecting = false;
                    match self.connect_modal.mode {
                        crate::state::ConnectMode::DirectSsh => {
                            self.connect_modal.error = Some(err);
                        }
                        crate::state::ConnectMode::RelayTunnel => {
                            self.connect_modal.relay_error = Some(err);
                        }
                    }
                }
                AppEvent::Disconnected => {
                    self.show_toast("Disconnected from remote host", false);
                }
                AppEvent::DirListed { path, entries } => {
                    self.remote_tree.loading.remove(&path);
                    self.remote_tree.children.insert(path, entries);
                }
                AppEvent::DirListFailed { path, error } => {
                    self.remote_tree.loading.remove(&path);
                    self.show_toast(format!("Failed to list `{path}`: {error}"), true);
                }
                AppEvent::FileLoaded { path, content } => {
                    self.remote_tree.loading_files.remove(&path);
                    if let Some(existing_idx) = self
                        .tabs
                        .iter()
                        .position(|t| matches!(&t.source, TabSource::Remote(p) if p == &path))
                    {
                        self.active_tab = Some(existing_idx);
                        self.pending_editor_focus = true;
                    } else {
                        self.create_editor_tab(TabSource::Remote(path), content, false);
                    }
                }
                AppEvent::FileLoadFailed { path, error } => {
                    self.remote_tree.loading_files.remove(&path);
                    self.show_toast(format!("Failed to open `{path}`: {error}"), true);
                }
                AppEvent::FileSaved { path } => {
                    if let Some(idx) = self
                        .tabs
                        .iter()
                        .position(|t| matches!(&t.source, TabSource::Remote(p) if p == &path))
                    {
                        self.tabs[idx].dirty = false;
                        self.tabs[idx].saving = false;
                        self.notify_lsp_saved(idx);
                    }
                    self.notify_lsp_watched_files(
                        LspScope::Remote,
                        &[(path_to_uri(&path, true), LspFileChangeType::Changed)],
                    );
                    self.show_toast(format!("Saved {path}"), false);
                }
                AppEvent::FileSaveFailed { path, error } => {
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| matches!(&t.source, TabSource::Remote(p) if p == &path))
                    {
                        tab.saving = false;
                    }
                    self.show_toast(format!("Save failed (`{path}`): {error}"), true);
                }
                AppEvent::FsMutationDone {
                    parent_dir,
                    message,
                    watched_changes,
                } => {
                    self.notify_lsp_watched_files(LspScope::Remote, &watched_changes);
                    self.show_toast(message, false);
                    if !parent_dir.is_empty() {
                        self.request_list_remote_dir(parent_dir);
                    }
                }
                AppEvent::FsMutationFailed(err) => {
                    self.show_toast(err, true);
                }
                AppEvent::TerminalOpened {
                    id,
                    title,
                    writer,
                    initial_command,
                } => {
                    let term = TerminalTab::new(id, title, writer.clone(), 100, 24);
                    self.terminals.push(term);
                    self.active_terminal = Some(self.terminals.len() - 1);
                    self.pending_terminal_focus = true;
                    if let Some(cmd) = initial_command {
                        let _ = writer.write_bytes(format!("{cmd}\r").into_bytes());
                    }
                }
                AppEvent::TerminalOutput { id, bytes } => {
                    if let Some(term) = self.terminals.iter_mut().find(|t| t.id == id) {
                        term.process_bytes(&bytes);
                    }
                }
                AppEvent::TerminalExited { id, exit_code } => {
                    if let Some(term) = self.terminals.iter_mut().find(|t| t.id == id) {
                        term.exited = true;
                        term.exit_code = exit_code;
                    }
                }
                AppEvent::TerminalError(err) => {
                    self.show_toast(format!("Terminal error: {err}"), true);
                }
                AppEvent::LspServerReady {
                    key,
                    client,
                    server_name,
                    workspace_roots,
                } => {
                    let scope_label = if key.0 == LspScope::Remote {
                        "Remote"
                    } else {
                        "Local"
                    };
                    self.lsp_servers.insert(
                        key,
                        LspServerSlot::Ready {
                            client,
                            server_name: server_name.clone(),
                            workspace_roots,
                        },
                    );
                    self.show_toast(format!("{scope_label} LSP ready: {server_name}"), false);
                }
                AppEvent::RemoteProjectRootResolved {
                    tab_path,
                    plugin_id,
                    root_dir,
                    open_as_workspace,
                } => {
                    self.pending_remote_root_probes
                        .remove(&(tab_path.clone(), plugin_id.clone()));
                    if open_as_workspace {
                        self.set_remote_workspace_root(root_dir);
                    } else if let Some(plugin) = self.plugins.resolve_lsp_for_path(&tab_path)
                        && plugin.plugin_id == plugin_id
                    {
                        let key = (LspScope::Remote, plugin_id);
                        self.attach_or_start_lsp_with_root(key, plugin, root_dir);
                    }
                }
                AppEvent::RemoteEnvProbed(env) => {
                    tracing::info!("Remote environment probed: {}", env.summary_label());
                    self.remote_env = Some(env);
                    self.spawn_all_lsp_binary_checks(LspScope::Remote);
                    if self.config.auto_check_lsp_updates {
                        self.spawn_missing_lsp_update_checks();
                    }
                }
                AppEvent::LspBinaryChecked { key, probe } => {
                    self.lsp_binary_status
                        .insert(key, LspBinaryStatus::Probed(probe));
                }
                AppEvent::LspUpstreamChecked { plugin_id, latest } => {
                    let status = match latest {
                        Some(info) => LspUpstreamStatus::Latest(info),
                        None => LspUpstreamStatus::Unavailable,
                    };
                    self.lsp_upstream_status.insert(plugin_id, status);
                }
                AppEvent::LspInstallFinished {
                    plugin_id,
                    plugin_name,
                    scope,
                    ok,
                    detail,
                } => {
                    self.installing_lsp_plugins.remove(&plugin_id);
                    if ok {
                        self.show_toast(
                            format!("Installed `{plugin_name}` LSP — restarting server..."),
                            false,
                        );
                        if scope == LspScope::Remote {
                            self.spawn_remote_env_probe();
                        } else {
                            self.local_env = TargetEnvironment::local_current();
                        }
                        self.spawn_lsp_binary_check_for_scope(&plugin_id, scope);
                        self.restart_plugin_lsp(&plugin_id);
                    } else {
                        self.show_toast(
                            format!("Failed to install `{plugin_name}` LSP: {detail}"),
                            true,
                        );
                    }
                }
                AppEvent::LspSandboxUninstalled {
                    plugin_id,
                    plugin_name,
                    scope,
                    ok,
                    detail,
                } => {
                    self.installing_lsp_plugins.remove(&plugin_id);
                    if ok {
                        self.show_toast(
                            format!(
                                "Removed `{plugin_name}` sandbox — restarting LSP..."
                            ),
                            false,
                        );
                        self.spawn_lsp_binary_check_for_scope(&plugin_id, scope);
                        self.restart_plugin_lsp(&plugin_id);
                    } else {
                        self.show_toast(
                            format!("Failed to remove `{plugin_name}` sandbox: {detail}"),
                            true,
                        );
                    }
                }
                AppEvent::LspServerFailed { key, error } => {
                    let plugin_id = key.1.clone();
                    self.lsp_servers
                        .insert(key, LspServerSlot::Failed(error.clone()));
                    self.show_toast(format!("LSP failed ({plugin_id}): {error}"), true);
                }
                AppEvent::LspServerExited { key } => {
                    self.lsp_servers.remove(&key);
                    self.lsp_progress.retain(|(k, _), _| k != &key);
                    for i in 0..self.tabs.len() {
                        if self.tab_lsp_binding(&self.tabs[i]).map(|(k, _, _)| k)
                            == Some(key.clone())
                        {
                            self.tabs[i].lsp_opened = false;
                            self.tabs[i].lsp_diagnostic_result_id = None;
                            self.tabs[i].pending_lsp_changes.clear();
                            self.tabs[i].lsp_force_full_sync = false;
                            let _ = self.tabs[i]
                                .editor
                                .clear_highlights_layer(SpanLayer::Semantic);
                            let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
                            let _ = self.tabs[i].editor.clear_inlay_hints(&mut measurer);
                            let _ = self.tabs[i].editor.clear_document_highlights();
                            let _ = self.tabs[i].editor.clear_links();
                            let _ = self.tabs[i].editor.clear_codelens(&mut measurer);
                            self.tabs[i].code_lenses.clear();
                            self.tabs[i].lsp_semantic_result_id = None;
                            self.tabs[i].lsp_semantic_raw_data.clear();
                            self.tabs[i].lsp_inlay_hints.clear();
                            self.tabs[i].lsp_document_colors.clear();
                            self.tabs[i].lsp_viewport_enhancements_range = None;
                            self.tabs[i].selection_range_chain.clear();
                            self.tabs[i].selection_range_idx = 0;
                            self.tabs[i].render_model = None;
                            if self.tabs[i].lsp_folding_active {
                                self.tabs[i].lsp_folding_active = false;
                                self.tabs[i].needs_highlight = true;
                            }
                        }
                    }
                }
                AppEvent::LspProgress { key, progress } => {
                    let map_key = (key, progress.token.clone());
                    match progress.kind {
                        LspProgressKind::Begin => {
                            let title = progress.title.unwrap_or_else(|| progress.token.clone());
                            self.lsp_progress.insert(
                                map_key,
                                LspProgressEntry {
                                    title,
                                    message: progress.message,
                                    percentage: progress.percentage,
                                    updated_at: Instant::now(),
                                },
                            );
                        }
                        LspProgressKind::Report => {
                            if let Some(entry) = self.lsp_progress.get_mut(&map_key) {
                                if let Some(msg) = progress.message {
                                    entry.message = Some(msg);
                                }
                                if let Some(pct) = progress.percentage {
                                    entry.percentage = Some(pct);
                                }
                                entry.updated_at = Instant::now();
                            } else {
                                self.lsp_progress.insert(
                                    map_key,
                                    LspProgressEntry {
                                        title: progress
                                            .title
                                            .unwrap_or_else(|| progress.token.clone()),
                                        message: progress.message,
                                        percentage: progress.percentage,
                                        updated_at: Instant::now(),
                                    },
                                );
                            }
                        }
                        LspProgressKind::End => {
                            self.lsp_progress.remove(&map_key);
                        }
                    }
                }
                AppEvent::LspDiagnostics {
                    scope,
                    uri,
                    diagnostics,
                } => {
                    self.apply_workspace_diagnostics(scope, &uri, diagnostics);
                }
                AppEvent::LspPullDiagnostics {
                    scope,
                    uri,
                    result_id,
                    diagnostics,
                } => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&uri, is_remote);
                    for tab in &mut self.tabs {
                        if tab.source.is_remote() == is_remote
                            && (tab.lsp_uri.as_deref() == Some(uri.as_str())
                                || paths_equivalent(&tab.path, &path, is_remote))
                        {
                            tab.lsp_diagnostic_result_id = result_id.clone();
                        }
                    }
                    if let Some(diags) = diagnostics {
                        self.apply_workspace_diagnostics(scope, &uri, diags);
                    }
                }
                AppEvent::LspCompletions {
                    request_seq,
                    tab_path,
                    line,
                    col,
                    mut items,
                } => {
                    if request_seq == self.completion.request_seq
                        && let Some(active_tab) = self.active_tab.and_then(|i| self.tabs.get(i))
                        && active_tab.path == tab_path
                        && active_tab.editor.cursor_position().line.max(0) as usize == line
                    {
                        let snippet_items =
                            self.collect_snippet_completions(active_tab.language_id.as_deref());
                        items.extend(snippet_items);
                        let prefix = extract_identifier_prefix(active_tab);
                        let has_match = if prefix.is_empty() {
                            !items.is_empty()
                        } else {
                            let lower = prefix.to_ascii_lowercase();
                            items.iter().any(|it| {
                                it.filter_text.to_ascii_lowercase().contains(&lower)
                            })
                        };
                        if !has_match {
                            self.completion.open = false;
                        } else {
                            self.completion.open = true;
                            self.completion.tab_path = tab_path;
                            self.completion.anchor_line = line;
                            self.completion.anchor_col = col;
                            self.completion.items = items;
                            self.completion.selected = 0;
                        }
                    }
                }
                AppEvent::LspHoverResult {
                    tab_path,
                    line,
                    col,
                    from_mouse,
                    hover,
                } => {
                    // Ignore stale mouse hover replies if pointer moved away while RPC was in flight
                    if from_mouse && self.hover.queried_pos != Some((line, col)) {
                        continue;
                    }
                    let mut diag_msgs = Vec::new();
                    if let Some(tab) = self.tabs.iter().find(|t| t.path == tab_path) {
                        let is_remote = tab.source.is_remote();
                        for d in &tab.diagnostics {
                            if d.range.start.line as usize <= line
                                && line <= d.range.end.line as usize
                            {
                                diag_msgs.push((
                                    d.severity,
                                    format_diagnostic_with_related(d, is_remote),
                                ));
                            }
                        }
                    }
                    let contents = hover.map(|h| h.contents).unwrap_or_default();
                    if !contents.is_empty() || !diag_msgs.is_empty() {
                        self.hover.open = true;
                        self.hover.tab_path = tab_path;
                        self.hover.line = line;
                        self.hover.col = col;
                        self.hover.contents = contents;
                        self.hover.diagnostics = diag_msgs;
                        self.hover.from_mouse = from_mouse;
                        self.hover.popup_rect = None;
                    }
                }
                AppEvent::LspDefinitionResult { scope, locations } => {
                    if let Some(loc) = locations.first() {
                        let is_remote = scope == LspScope::Remote;
                        let target_path = uri_to_path(&loc.uri, is_remote);
                        self.jump_to_location(
                            target_path,
                            is_remote,
                            loc.range.start.line as usize,
                            loc.range.start.character as usize,
                        );
                    } else {
                        self.show_toast("No definition found at cursor", false);
                    }
                }
                AppEvent::LspFormatResult { tab_path, edits } => {
                    if let Some(idx) = self.tabs.iter().position(|t| t.path == tab_path) {
                        if edits.is_empty() {
                            self.show_toast("Document already formatted", false);
                        } else {
                            self.apply_text_edits(idx, &edits);
                            self.show_toast("Formatted document via LSP", false);
                        }
                    }
                }
                AppEvent::LspFoldingRanges {
                    scope,
                    uri,
                    version,
                    ranges,
                } => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&uri, is_remote);
                    for tab in &mut self.tabs {
                        if tab.source.is_remote() == is_remote
                            && tab.lsp_version == version
                            && (tab.lsp_uri.as_deref() == Some(uri.as_str())
                                || paths_equivalent(&tab.path, &path, is_remote))
                        {
                            let rules = tab
                                .language_id
                                .as_deref()
                                .map(|lang| self.plugins.folding_rules_for_language(lang))
                                .unwrap_or_default();
                            let regions = resolve_lsp_fold_regions(
                                &ranges,
                                tab.editor.document(),
                                &rules,
                            );
                            let _ = tab.editor.set_fold_regions(&regions);
                            tab.lsp_folding_active = true;
                            tab.render_model = None;
                        }
                    }
                }
                AppEvent::LspSemanticTokensPatch {
                    scope,
                    uri,
                    version,
                    result_id,
                    full_data,
                    edits,
                } => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&uri, is_remote);
                    for i in 0..self.tabs.len() {
                        let matches = {
                            let tab = &self.tabs[i];
                            tab.source.is_remote() == is_remote
                                && tab.lsp_version == version
                                && (tab.lsp_uri.as_deref() == Some(uri.as_str())
                                    || paths_equivalent(&tab.path, &path, is_remote))
                        };
                        if !matches {
                            continue;
                        }
                        if let Some(data) = &full_data {
                            self.tabs[i].lsp_semantic_raw_data = data.clone();
                        } else if !edits.is_empty() {
                            apply_semantic_tokens_edits(
                                &mut self.tabs[i].lsp_semantic_raw_data,
                                &edits,
                            );
                        }
                        self.tabs[i].lsp_semantic_result_id = result_id.clone();
                        let decoded = self
                            .ready_lsp_client(&self.tabs[i])
                            .map(|(_, _, c)| {
                                c.decode_semantic_tokens_raw(&self.tabs[i].lsp_semantic_raw_data)
                            })
                            .unwrap_or_default();
                        apply_semantic_tokens_to_tab(
                            &mut self.tabs[i],
                            &self.token_palette,
                            &decoded,
                        );
                    }
                }
                AppEvent::LspSemanticTokensRange {
                    scope,
                    uri,
                    version,
                    tokens,
                } => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&uri, is_remote);
                    for tab in &mut self.tabs {
                        if tab.source.is_remote() == is_remote
                            && tab.lsp_version == version
                            && (tab.lsp_uri.as_deref() == Some(uri.as_str())
                                || paths_equivalent(&tab.path, &path, is_remote))
                        {
                            apply_semantic_tokens_to_tab(tab, &self.token_palette, &tokens);
                        }
                    }
                }
                AppEvent::LspInlayHints {
                    scope,
                    uri,
                    version,
                    hints,
                } => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&uri, is_remote);
                    let mut measurer =
                        self.measurer_factory.create(self.config.editor.font_size);
                    for tab in &mut self.tabs {
                        if tab.source.is_remote() == is_remote
                            && tab.lsp_version == version
                            && (tab.lsp_uri.as_deref() == Some(uri.as_str())
                                || paths_equivalent(&tab.path, &path, is_remote))
                        {
                            tab.lsp_inlay_hints = hints.clone();
                            rebuild_tab_inlay_hints(tab, &mut measurer);
                        }
                    }
                }
                AppEvent::LspDocumentColors {
                    scope,
                    uri,
                    version,
                    colors,
                } => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&uri, is_remote);
                    let mut measurer =
                        self.measurer_factory.create(self.config.editor.font_size);
                    for tab in &mut self.tabs {
                        if tab.source.is_remote() == is_remote
                            && tab.lsp_version == version
                            && (tab.lsp_uri.as_deref() == Some(uri.as_str())
                                || paths_equivalent(&tab.path, &path, is_remote))
                        {
                            tab.lsp_document_colors = colors.clone();
                            rebuild_tab_inlay_hints(tab, &mut measurer);
                        }
                    }
                }
                AppEvent::LspDocumentHighlights {
                    scope,
                    uri,
                    line,
                    col,
                    highlights,
                } => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&uri, is_remote);
                    let mut by_line: BTreeMap<u32, Vec<DocumentHighlight>> = BTreeMap::new();
                    for h in highlights {
                        if h.range.start.line != h.range.end.line {
                            continue;
                        }
                        let len = h
                            .range
                            .end
                            .character
                            .saturating_sub(h.range.start.character);
                        if len == 0 {
                            continue;
                        }
                        let kind = match h.kind {
                            LspDocumentHighlightKind::Text => DocumentHighlightKind::Text,
                            LspDocumentHighlightKind::Read => DocumentHighlightKind::Read,
                            LspDocumentHighlightKind::Write => DocumentHighlightKind::Write,
                        };
                        by_line
                            .entry(h.range.start.line)
                            .or_default()
                            .push(DocumentHighlight {
                                column: h.range.start.character,
                                length: len,
                                kind,
                            });
                    }
                    let batch: Vec<(u32, Vec<DocumentHighlight>)> = by_line.into_iter().collect();
                    for tab in &mut self.tabs {
                        if tab.source.is_remote() == is_remote
                            && (tab.lsp_uri.as_deref() == Some(uri.as_str())
                                || paths_equivalent(&tab.path, &path, is_remote))
                        {
                            let pos = tab.editor.cursor_position();
                            if pos.line.max(0) as usize == line
                                && pos.column.max(0) as usize == col
                            {
                                let _ = tab.editor.clear_document_highlights();
                                if !batch.is_empty() {
                                    let _ =
                                        tab.editor.set_batch_line_document_highlights(&batch);
                                }
                                tab.render_model = None;
                            }
                        }
                    }
                }
                AppEvent::LspSignatureHelpResult {
                    tab_path,
                    line,
                    col,
                    help,
                } => {
                    if let Some(active_tab) = self.active_tab.and_then(|i| self.tabs.get(i))
                        && active_tab.path == tab_path
                        && active_tab.editor.cursor_position().line.max(0) as usize == line
                    {
                        if let Some(sig_help) = help {
                            self.signature_help.open = true;
                            self.signature_help.tab_path = tab_path;
                            self.signature_help.line = line;
                            self.signature_help.col = col;
                            self.signature_help.help = Some(sig_help);
                        } else {
                            self.signature_help.open = false;
                            self.signature_help.help = None;
                        }
                    }
                }
                AppEvent::LspCodeActionsResult {
                    tab_path,
                    line,
                    col,
                    actions,
                } => {
                    if actions.is_empty() {
                        self.code_action.open = false;
                        self.show_toast("No code actions available at cursor", false);
                    } else {
                        self.code_action.open = true;
                        self.code_action.tab_path = tab_path;
                        self.code_action.line = line;
                        self.code_action.col = col;
                        self.code_action.actions = actions;
                        self.code_action.selected = 0;
                    }
                }
                AppEvent::LspWorkspaceEditReady { scope, edit, toast } => {
                    self.apply_workspace_edit(scope, edit, toast);
                }
                AppEvent::LspPrepareRenameResult {
                    tab_idx,
                    scope,
                    uri,
                    line,
                    col,
                    placeholder,
                } => {
                    self.rename_modal = RenameModalState {
                        open: true,
                        tab_idx,
                        scope: Some(scope),
                        uri,
                        line,
                        col,
                        new_name: placeholder,
                        request_focus: true,
                    };
                }
                AppEvent::LspReferencesResult {
                    scope,
                    title,
                    locations,
                    jump_if_single,
                } => {
                    if locations.is_empty() {
                        self.show_toast(format!("No {title} found"), false);
                    } else if jump_if_single && locations.len() == 1 {
                        let loc = &locations[0];
                        let is_remote = scope == LspScope::Remote;
                        let target_path = uri_to_path(&loc.uri, is_remote);
                        self.jump_to_location(
                            target_path,
                            is_remote,
                            loc.range.start.line as usize,
                            loc.range.start.character as usize,
                        );
                    } else {
                        let is_remote = scope == LspScope::Remote;
                        self.references_title = title;
                        self.references = locations
                            .into_iter()
                            .map(|loc| ReferenceEntry {
                                path: uri_to_path(&loc.uri, is_remote),
                                is_remote,
                                line: loc.range.start.line as usize,
                                column: loc.range.start.character as usize,
                            })
                            .collect();
                        self.terminal_visible = true;
                        self.bottom_panel_tab = BottomPanelTab::References;
                    }
                }
                AppEvent::LspDocumentSymbolsResult { tab_path, symbols } => {
                    if symbols.is_empty() {
                        self.show_toast("No symbols reported by LSP for this file", false);
                    } else {
                        self.symbol_outline = SymbolOutlineState {
                            open: true,
                            tab_path,
                            query: String::new(),
                            symbols,
                            selected: 0,
                            request_focus: true,
                        };
                    }
                }
                AppEvent::LspWorkspaceSymbolsResult {
                    scope,
                    query,
                    symbols,
                } => {
                    if self.workspace_symbol.open
                        && self.workspace_symbol.scope == Some(scope)
                        && self.workspace_symbol.query == query
                    {
                        for sym in symbols {
                            if self.workspace_symbol.results.len() >= 250 {
                                break;
                            }
                            let dup = self.workspace_symbol.results.iter().any(|existing| {
                                existing.name == sym.name
                                    && existing.location.uri == sym.location.uri
                                    && existing.location.range.start == sym.location.range.start
                            });
                            if !dup {
                                self.workspace_symbol.results.push(sym);
                            }
                        }
                    }
                }
                AppEvent::LspDocumentLinks {
                    scope,
                    uri,
                    version,
                    links,
                } => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&uri, is_remote);
                    let mut by_line: BTreeMap<u32, Vec<LinkSpan>> = BTreeMap::new();
                    for link in links {
                        let Some(target) = link.target.filter(|t| !t.is_empty()) else {
                            continue;
                        };
                        if link.range.start.line != link.range.end.line {
                            continue;
                        }
                        let len = link
                            .range
                            .end
                            .character
                            .saturating_sub(link.range.start.character);
                        if len == 0 {
                            continue;
                        }
                        by_line.entry(link.range.start.line).or_default().push(LinkSpan {
                            column: link.range.start.character,
                            length: len,
                            target,
                        });
                    }
                    let batch: Vec<(u32, Vec<LinkSpan>)> = by_line
                        .into_iter()
                        .map(|(line, mut spans)| {
                            spans.sort_by_key(|s| s.column);
                            (line, spans)
                        })
                        .collect();
                    for tab in &mut self.tabs {
                        if tab.source.is_remote() == is_remote
                            && tab.lsp_version == version
                            && (tab.lsp_uri.as_deref() == Some(uri.as_str())
                                || paths_equivalent(&tab.path, &path, is_remote))
                        {
                            let _ = tab.editor.clear_links();
                            if !batch.is_empty() {
                                let _ = tab.editor.set_batch_line_links(&batch);
                            }
                            tab.render_model = None;
                        }
                    }
                }
                AppEvent::LspCodeLenses {
                    scope,
                    uri,
                    version,
                    lenses,
                } => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&uri, is_remote);
                    let resolved: Vec<LspCodeLens> = lenses
                        .into_iter()
                        .filter(|l| l.title.as_deref().is_some_and(|t| !t.trim().is_empty()))
                        .collect();
                    let mut by_line: BTreeMap<u32, Vec<CodeLensItem>> = BTreeMap::new();
                    for (idx, lens) in resolved.iter().enumerate() {
                        let text = lens.title.clone().unwrap_or_default();
                        by_line
                            .entry(lens.range.start.line)
                            .or_default()
                            .push(CodeLensItem {
                                column: lens.range.start.character as i32,
                                command_id: (idx + 1) as i32,
                                text,
                            });
                    }
                    let batch: Vec<(u32, Vec<CodeLensItem>)> = by_line.into_iter().collect();
                    let mut measurer =
                        self.measurer_factory.create(self.config.editor.font_size);
                    for tab in &mut self.tabs {
                        if tab.source.is_remote() == is_remote
                            && tab.lsp_version == version
                            && (tab.lsp_uri.as_deref() == Some(uri.as_str())
                                || paths_equivalent(&tab.path, &path, is_remote))
                        {
                            tab.code_lenses = resolved.clone();
                            let _ = tab.editor.clear_codelens(&mut measurer);
                            if !batch.is_empty() {
                                let _ = tab
                                    .editor
                                    .set_batch_line_codelens(&batch, &mut measurer);
                            }
                            tab.render_model = None;
                        }
                    }
                }
                AppEvent::LspRefresh { key, kind } => {
                    self.handle_lsp_refresh(&key, kind);
                }
                AppEvent::LspSelectionRangesResult {
                    tab_path,
                    line,
                    col,
                    ranges,
                } => {
                    if let Some(idx) = self.tabs.iter().position(|t| t.path == tab_path)
                        && !ranges.is_empty()
                    {
                        let cur_sel = self.tabs[idx].editor.selection_range().map(|r| LspRange {
                            start: LspPosition {
                                line: r.start.line.max(0) as u32,
                                character: r.start.column.max(0) as u32,
                            },
                            end: LspPosition {
                                line: r.end.line.max(0) as u32,
                                character: r.end.column.max(0) as u32,
                            },
                        });
                        let target_idx = if let Some(sel) = cur_sel {
                            ranges
                                .iter()
                                .position(|r| {
                                    r.start <= sel.start && r.end >= sel.end && *r != sel
                                })
                                .unwrap_or(ranges.len() - 1)
                        } else {
                            let pos = LspPosition {
                                line: line as u32,
                                character: col as u32,
                            };
                            ranges
                                .iter()
                                .position(|r| r.start <= pos && pos <= r.end)
                                .unwrap_or(0)
                        };
                        let chosen = ranges[target_idx];
                        self.tabs[idx].selection_range_chain = ranges;
                        self.tabs[idx].selection_range_idx = target_idx;
                        let mut measurer =
                            self.measurer_factory.create(self.config.editor.font_size);
                        let _ = self.tabs[idx].editor.set_selection(
                            chosen.start.line as usize,
                            chosen.start.character as usize,
                            chosen.end.line as usize,
                            chosen.end.character as usize,
                            &mut measurer,
                        );
                        self.tabs[idx].ensure_cursor_comfort = true;
                        self.tabs[idx].render_model = None;
                    }
                }
                AppEvent::LspCallHierarchyReady {
                    scope,
                    root,
                    direction,
                    calls,
                } => {
                    self.call_hierarchy = CallHierarchyState {
                        open: true,
                        scope: Some(scope),
                        root: Some(root),
                        direction,
                        calls,
                        selected: 0,
                        loading: false,
                    };
                }
                AppEvent::LspOnTypeFormatResult {
                    tab_path,
                    version,
                    edits,
                } => {
                    if !edits.is_empty()
                        && let Some(idx) = self
                            .tabs
                            .iter()
                            .position(|t| t.path == tab_path && t.lsp_version == version)
                    {
                        self.apply_text_edits(idx, &edits);
                    }
                }
                AppEvent::LspAdditionalEdits { tab_path, edits } => {
                    if !edits.is_empty()
                        && let Some(idx) = self.tabs.iter().position(|t| t.path == tab_path)
                    {
                        self.apply_additional_text_edits_preserving_caret(idx, &edits);
                    }
                }
                AppEvent::RemoteWorkspaceEditDone { message } => {
                    self.show_toast(message, false);
                }
                AppEvent::OpenVsxSearchFinished {
                    total_size,
                    extensions,
                } => {
                    self.plugin_form.openvsx_loading = false;
                    self.plugin_form.openvsx_error = None;
                    self.plugin_form.openvsx_total = total_size;
                    self.plugin_form.openvsx_results = extensions;
                }
                AppEvent::OpenVsxSearchFailed(err) => {
                    self.plugin_form.openvsx_loading = false;
                    self.plugin_form.openvsx_error = Some(err);
                }
                AppEvent::OpenVsxDetailsLoaded {
                    extension_id,
                    details,
                } => {
                    if let Some(st) = &mut self.extension_detail
                        && st.extension_id.eq_ignore_ascii_case(&extension_id)
                    {
                        st.loading_openvsx = false;
                        st.openvsx_error = None;
                        st.openvsx_details = Some(*details);
                    }
                }
                AppEvent::OpenVsxDetailsFailed {
                    extension_id,
                    error,
                } => {
                    if let Some(st) = &mut self.extension_detail
                        && st.extension_id.eq_ignore_ascii_case(&extension_id)
                    {
                        st.loading_openvsx = false;
                        st.openvsx_error = Some(error);
                    }
                }
                AppEvent::VsixInstallFinished {
                    id,
                    name,
                    first_theme_id,
                } => {
                    self.plugin_form
                        .installing_ids
                        .remove(&id.to_ascii_lowercase());
                    self.config.disabled_plugins.retain(|d| !d.eq_ignore_ascii_case(&id));
                    let auto_applied = if self.config.active_theme.is_none()
                        && first_theme_id.is_some()
                    {
                        self.config.active_theme = first_theme_id;
                        true
                    } else {
                        false
                    };
                    let _ = save_config(&self.config);
                    self.reload_plugins();
                    if self
                        .extension_detail
                        .as_ref()
                        .is_some_and(|st| st.extension_id.eq_ignore_ascii_case(&id))
                    {
                        self.sync_extension_detail_from_installed(&id);
                    }
                    let note = if auto_applied { " — theme applied" } else { "" };
                    self.show_toast(format!("Installed `{name}` (.vsix){note}"), false);
                }
                AppEvent::VsixInstallFailed { id, error } => {
                    self.plugin_form
                        .installing_ids
                        .remove(&id.to_ascii_lowercase());
                    self.show_toast(format!("Failed to install `{id}`: {error}"), true);
                }
            }
        }
    }

    /// Resolves which highlight plugin is active for `tab_idx`, detecting multi-plugin conflicts
    /// across ALL enabled `.yare` (SweetLine) and `.vsix` (TextMate) extensions.
    pub fn resolve_tab_highlighter(&mut self, tab_idx: usize) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        if matches!(tab.source, TabSource::Untitled { .. }) {
            return;
        }
        let path = tab.path.clone();
        let pref_key = self.plugins.file_grammar_preference_key(&path);
        let matches = self.plugins.matching_grammars_for_path(&path);
        let candidates: Vec<GrammarChoice> = matches
            .into_iter()
            .filter_map(|g| {
                let backend = match g.engine {
                    GrammarEngine::SweetLine => GrammarBackend::SweetLine,
                    GrammarEngine::TextMate => GrammarBackend::TextMate,
                };
                // Only offer grammars that compiled cleanly into the syntax engine
                self.syntax.backend_for_grammar(&g.id)?;
                Some(GrammarChoice {
                    id: g.id,
                    plugin_name: g.plugin_name,
                    engine: backend,
                    syntax_key: g.syntax_key,
                })
            })
            .collect();

        let pref = self.config.preferred_grammars.get(&pref_key).map(String::as_str);
        let (chosen_choice, unresolved_conflict) = resolve_grammar_selection(&candidates, pref);

        let chosen_id = chosen_choice.as_ref().map(|c| c.id.clone());
        let chosen_engine = chosen_choice.as_ref().map(|c| c.engine);
        let chosen_label = chosen_choice
            .as_ref()
            .map(GrammarChoice::display_label)
            .unwrap_or_default();

        let doc_text = self.tabs[tab_idx]
            .editor
            .document()
            .map(|d| d.text_utf8())
            .unwrap_or_default();
        let tab_size = i32::from(self.config.editor.tab_size);

        let new_sl_session = if chosen_engine == Some(GrammarBackend::SweetLine)
            && let Some(gid) = chosen_id.as_deref()
        {
            self.syntax
                .create_sweetline_session(gid, &path, &doc_text, tab_size)
        } else {
            None
        };

        let tab = &mut self.tabs[tab_idx];
        tab.grammar_candidates = candidates;
        tab.grammar_conflict_unresolved = unresolved_conflict;
        tab.active_grammar_id = chosen_id.clone();
        tab.active_grammar_engine = chosen_engine;
        tab.active_grammar_label = chosen_label;
        tab.sweetline_session = new_sl_session;
        tab.sweetline_last_viewport = None;
        tab.sweetline_viewport_dirty = tab.sweetline_session.is_some();
        tab.pending_text_changes.clear();

        let _ = tab.editor.clear_highlights_layer(SpanLayer::Syntax);
        if tab.sweetline_session.is_some() {
            tab.needs_highlight = false;
            self.refresh_sweetline_for_tab(tab_idx);
        } else if let Some(gid) = chosen_id.as_deref() {
            let spans = self
                .syntax
                .highlight_with_grammar(gid, &doc_text, &self.token_palette);
            if !spans.is_empty() {
                let _ = self.tabs[tab_idx]
                    .editor
                    .set_batch_line_spans(SpanLayer::Syntax, &spans);
            }
            self.tabs[tab_idx].needs_highlight = false;
            self.tabs[tab_idx].render_model = None;
        } else {
            self.tabs[tab_idx].needs_highlight = false;
            self.tabs[tab_idx].render_model = None;
        }
    }

    /// Persists the user's explicit highlight plugin choice for this file type and updates all
    /// open tabs sharing the same extension/filename immediately.
    pub fn select_grammar_for_tab(&mut self, tab_idx: usize, choice: Option<String>) {
        let Some(path) = self.tabs.get(tab_idx).map(|t| t.path.clone()) else {
            return;
        };
        let pref_key = self.plugins.file_grammar_preference_key(&path);
        let chosen_label = choice
            .as_deref()
            .and_then(|gid| {
                self.tabs
                    .get(tab_idx)
                    .and_then(|t| t.grammar_candidates.iter().find(|c| c.id == gid))
                    .map(GrammarChoice::display_label)
            })
            .unwrap_or_else(|| "Plain Text (Off)".to_string());

        let stored = choice.unwrap_or_else(|| "__none__".to_string());
        self.config
            .preferred_grammars
            .insert(pref_key.clone(), stored);
        let _ = save_config(&self.config);

        for i in 0..self.tabs.len() {
            if !matches!(self.tabs[i].source, TabSource::Untitled { .. })
                && self.plugins.file_grammar_preference_key(&self.tabs[i].path) == pref_key
            {
                self.resolve_tab_highlighter(i);
            }
        }
        self.show_toast(format!("Syntax highlighter: {chosen_label}"), false);
    }

    /// Applies incremental UTF-16 edits, queries viewport-budgeted SweetLine tokens & Dyck scope
    /// indent guides, and schedules cooperative background frontier advancement when needed.
    pub fn refresh_sweetline_for_tab(&mut self, tab_idx: usize) {
        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return;
        };
        if tab.sweetline_session.is_none() {
            return;
        }

        // 1. Drain incremental UTF-16 edits produced by SweetEditor into SweetLineSession
        let pending = std::mem::take(&mut tab.pending_text_changes);
        if !pending.is_empty() {
            let mut patch_ok = true;
            if let Some(session) = tab.sweetline_session.as_mut() {
                for ch in &pending {
                    let sl = ch.range.start.line.max(0) as u32;
                    let sc = ch.range.start.column.max(0) as u32;
                    let el = ch.range.end.line.max(0) as u32;
                    let ec = ch.range.end.column.max(0) as u32;
                    if session.patch_utf16(sl, sc, el, ec, &ch.new_text).is_err() {
                        patch_ok = false;
                        break;
                    }
                }
            }
            if !patch_ok
                && let Some(full) = tab.editor.document().map(|d| d.text_utf8())
                && let Some(session) = tab.sweetline_session.as_mut()
            {
                let _ = session.reset_full_text(&full);
            }
            tab.sweetline_viewport_dirty = true;
        }

        // 2. Compute visible viewport line window (with small overscan for smooth scrolling)
        let total_lines = tab
            .sweetline_session
            .as_ref()
            .map_or(0, yare_syntax::SweetLineSession::line_count);
        if total_lines == 0 {
            return;
        }
        let (vis_start, vis_end) = if let Some(model) = &tab.render_model
            && !model.lines.is_empty()
        {
            let first = model
                .lines
                .iter()
                .map(|l| l.logical_line.max(0) as u32)
                .min()
                .unwrap_or(0);
            let last = model
                .lines
                .iter()
                .map(|l| l.logical_line.max(0) as u32)
                .max()
                .unwrap_or(first);
            let start = first.saturating_sub(16);
            let end = (last + 32).min(total_lines);
            (start, end.max(start + 1).min(total_lines))
        } else {
            (0, total_lines.min(140))
        };

        // 3. Advance exact frontier cooperatively if behind viewport
        let mut need_followup = false;
        let mut frontier_changed = false;
        if let Some(session) = tab.sweetline_session.as_mut()
            && session.exact_frontier() < vis_end
            && let Ok((changed, frontier)) =
                session.advance_highlight(vis_end.saturating_sub(1), 2500)
        {
            if changed {
                frontier_changed = true;
            }
            if frontier < vis_end {
                need_followup = true;
            }
        }

        let viewport_moved = tab.sweetline_last_viewport != Some((vis_start, vis_end));
        if !tab.sweetline_viewport_dirty && !viewport_moved && !frontier_changed {
            if need_followup {
                self.notifier.request_repaint();
            }
            return;
        }

        // 4. Query viewport highlight (approximate fallback guarantees instant frame on huge jumps)
        let line_count = vis_end.saturating_sub(vis_start).max(1);
        let query_res = tab
            .sweetline_session
            .as_mut()
            .and_then(|s| s.query_viewport_highlight(vis_start, line_count, false, 3000).ok());

        if let Some(vp) = query_res {
            let batch: Vec<(u32, Vec<StyleSpan>)> = vp
                .lines
                .into_iter()
                .map(|(line_no, toks)| {
                    let spans = toks
                        .into_iter()
                        .map(|t| StyleSpan {
                            column: t.start,
                            length: t.length,
                            style_id: t.style_id,
                        })
                        .collect();
                    (line_no, spans)
                })
                .collect();
            let _ = tab.editor.set_batch_line_spans(SpanLayer::Syntax, &batch);
            if vp.is_approximate || vp.budget_exceeded || vp.exact_frontier_line < vis_end {
                need_followup = true;
            }

            // 5. Upgrade indent guides using SweetLine's Dyck scope analyzer when available
            if let Some(guides) = tab
                .sweetline_session
                .as_mut()
                .and_then(|s| s.query_indent_guides(vis_start, line_count, 1500).ok())
                && !guides.is_empty()
            {
                let se_guides: Vec<IndentGuide> = guides
                    .into_iter()
                    .map(|g| IndentGuide {
                        start: TextPosition {
                            line: g.start_line,
                            column: g.column,
                        },
                        end: TextPosition {
                            line: g.end_line,
                            column: g.column,
                        },
                    })
                    .collect();
                let _ = tab.editor.set_indent_guides(&se_guides);
            }

            tab.sweetline_viewport_dirty = false;
            tab.sweetline_last_viewport = Some((vis_start, vis_end));
            tab.render_model = None;
        }

        if need_followup {
            self.notifier.request_repaint();
        }
    }

    pub fn default_external_theme_id(&self) -> Option<String> {
        let themes = self.plugins.all_themes();
        themes
            .iter()
            .find(|th| {
                !th.ui_theme.eq_ignore_ascii_case("vs")
                    && !th.ui_theme.eq_ignore_ascii_case("hc-light")
            })
            .or_else(|| themes.first())
            .map(|th| th.id.clone())
    }

    pub fn resolved_active_theme_id(&self) -> Option<String> {
        match self.config.active_theme.as_deref() {
            Some("") => None,
            Some(id) => {
                if self
                    .plugins
                    .all_themes()
                    .iter()
                    .any(|th| th.id == id || th.label.eq_ignore_ascii_case(id))
                {
                    Some(id.to_string())
                } else {
                    self.default_external_theme_id()
                }
            }
            None => self.default_external_theme_id(),
        }
    }

    pub fn sync_syntax_and_theme(&mut self) {
        // 1. Apply active external color theme (or minimal pure-black fallback) FIRST so SweetLine
        //    style name registration binds directly to the active theme's `TokenPalette`.
        let loaded_theme = self
            .resolved_active_theme_id()
            .as_deref()
            .and_then(|id| self.plugins.load_theme(id));

        let (ui_theme, palette) = if let Some(vt) = loaded_theme {
            let ui = WorkbenchTheme::from_vscode_theme(&vt);
            let rules: Vec<TokenColorRuleInput> = vt
                .token_colors
                .iter()
                .map(|r| TokenColorRuleInput {
                    scopes: r.scopes.clone(),
                    foreground: r.foreground.clone(),
                    background: r.background.clone(),
                    font_style: r.font_style.clone(),
                })
                .collect();
            let pal = if rules.is_empty() {
                TokenPalette::neutral_fallback()
            } else {
                TokenPalette::from_vscode_rules(&rules)
            };
            (ui, pal)
        } else {
            (
                WorkbenchTheme::default_neutral(),
                TokenPalette::neutral_fallback(),
            )
        };

        self.active_theme = ui_theme;
        self.theme_revision = self.theme_revision.wrapping_add(1);
        self.token_palette = palette;

        // 2. Rebuild BOTH SweetLine & TextMate dynamic grammar pools from enabled external plugins
        let specs: Vec<ExternalGrammarSpec> = self
            .plugins
            .all_grammars()
            .into_iter()
            .map(|g| ExternalGrammarSpec {
                id: g.id,
                backend: match g.engine {
                    GrammarEngine::SweetLine => GrammarBackend::SweetLine,
                    GrammarEngine::TextMate => GrammarBackend::TextMate,
                },
                language_id: g.language_id,
                syntax_key: g.syntax_key,
                path: g.path,
                inline_style: g.inline_style,
                macros: g.macros,
                extensions: g.extensions,
                filenames: g.filenames,
            })
            .collect();
        let warnings = crash::run_guarded("syntax grammar rebuild", || {
            self.syntax.rebuild(&specs, &self.token_palette)
        })
        .unwrap_or_default();
        if !warnings.is_empty() {
            tracing::warn!("{} external grammar(s) failed to load", warnings.len());
        }

        // 3. Register merged theme styles + any SweetLine inline palette styles on every open tab
        let render_colors = ui_theme.editor_render_colors();
        let range_styles = ui_theme.editor_range_effect_styles();
        let mut combined_styles = self.token_palette.sweeteditor_styles().to_vec();
        combined_styles.extend_from_slice(self.syntax.extra_text_styles());

        for i in 0..self.tabs.len() {
            {
                let tab = &mut self.tabs[i];
                let _ = tab.editor.set_render_colors(&render_colors);
                let _ = tab.editor.set_range_effect_styles(&range_styles);
                let _ = tab.editor.register_batch_text_styles(&combined_styles);
                if !matches!(tab.source, TabSource::Untitled { .. }) {
                    let resolved = self.plugins.resolve_language_for_path(&tab.path);
                    tab.language_id = resolved.as_ref().map(|l| l.id.clone());
                    tab.language_name = resolved
                        .as_ref()
                        .map(|l| l.display_name.clone())
                        .unwrap_or_else(|| "Plain Text".to_string());
                    apply_language_config_to_editor(&mut tab.editor, resolved.as_ref());
                    if !tab.lsp_folding_active
                        && let Some(text) = tab.editor.document().map(|d| d.text_utf8())
                    {
                        let lang_fold_ctx = resolved
                            .as_ref()
                            .and_then(|l| l.configuration.as_ref())
                            .map(to_language_folding_context);
                        let fold_specs = tab
                            .language_id
                            .as_deref()
                            .map(|lang_id| {
                                to_folding_rule_specs(
                                    &self.plugins.folding_rules_for_language(lang_id),
                                )
                            })
                            .unwrap_or_default();
                        let tab_path = tab.path.clone();
                        let tab_size = usize::from(self.config.editor.tab_size);
                        let structure =
                            crash::run_guarded(format!("code folding ({tab_path})"), || {
                                analyze_structure_with_rules(
                                    &text,
                                    tab_size,
                                    lang_fold_ctx.as_ref(),
                                    &fold_specs,
                                )
                            })
                            .unwrap_or_default();
                        let _ = tab.editor.set_fold_regions(&structure.fold_regions);
                        if tab.sweetline_session.is_none() {
                            let _ = tab.editor.set_indent_guides(&structure.indent_guides);
                        }
                        tab.render_model = None;
                    }
                }
            }
            self.resolve_tab_highlighter(i);
        }
        for term in &mut self.terminals {
            term.render_revision = term.render_revision.wrapping_add(1);
        }
    }

    pub fn refresh_debounced_syntax(&mut self) {
        let tab_size = usize::from(self.config.editor.tab_size);
        for i in 0..self.tabs.len() {
            if !self.tabs[i].needs_highlight {
                continue;
            }
            let ready = self.tabs[i]
                .last_edit_at
                .map(|t| t.elapsed() >= Duration::from_millis(120))
                .unwrap_or(true);
            if !ready {
                self.notifier
                    .request_repaint_after(Duration::from_millis(130));
                continue;
            }
            self.tabs[i].needs_highlight = false;
            let Some(text) = self.tabs[i].editor.document().map(|d| d.text_utf8()) else {
                continue;
            };
            let resolved_lang = if matches!(self.tabs[i].source, TabSource::Untitled { .. }) {
                None
            } else {
                self.plugins.resolve_language_for_path(&self.tabs[i].path)
            };
            let lang_fold_ctx = resolved_lang
                .as_ref()
                .and_then(|l| l.configuration.as_ref())
                .map(to_language_folding_context);
            let fold_specs = self.tabs[i]
                .language_id
                .as_deref()
                .map(|lang_id| to_folding_rule_specs(&self.plugins.folding_rules_for_language(lang_id)))
                .unwrap_or_default();
            let tab_path = self.tabs[i].path.clone();
            let structure = crash::run_guarded(format!("code folding ({tab_path})"), || {
                analyze_structure_with_rules(&text, tab_size, lang_fold_ctx.as_ref(), &fold_specs)
            })
            .unwrap_or_default();

            // SweetLine tabs update their syntax spans incrementally in `refresh_sweetline_for_tab`;
            // here we only refresh TextMate spans and plugin/indentation fold regions.
            let is_sweetline = self.tabs[i].sweetline_session.is_some();
            if !is_sweetline {
                let grammar_id = self.tabs[i].active_grammar_id.clone();
                let spans = grammar_id
                    .as_deref()
                    .and_then(|gid| {
                        crash::run_guarded(format!("syntax highlight ({gid})"), || {
                            self.syntax
                                .highlight_with_grammar(gid, &text, &self.token_palette)
                        })
                    })
                    .unwrap_or_default();
                let tab = &mut self.tabs[i];
                let _ = tab.editor.clear_highlights_layer(SpanLayer::Syntax);
                if !spans.is_empty() {
                    let _ = tab.editor.set_batch_line_spans(SpanLayer::Syntax, &spans);
                }
                let _ = tab.editor.set_indent_guides(&structure.indent_guides);
            }

            let tab = &mut self.tabs[i];
            if !tab.lsp_folding_active {
                let _ = tab.editor.set_fold_regions(&structure.fold_regions);
            }
            tab.render_model = None;
        }
    }

    pub fn adjust_font_size(&mut self, delta: f32) {
        let next = (self.config.editor.font_size + delta).clamp(10.0, 28.0);
        if (next - self.config.editor.font_size).abs() > 0.05 {
            self.config.editor.font_size = next;
            let mut measurer = self.measurer_factory.create(next);
            for tab in &mut self.tabs {
                let _ = tab.editor.on_font_metrics_changed(&mut measurer);
                tab.render_model = None;
            }
            let _ = save_config(&self.config);
        }
    }

    pub fn toggle_word_wrap(&mut self) {
        self.config.editor.wrap_lines = !self.config.editor.wrap_lines;
        let mode = if self.config.editor.wrap_lines {
            WrapMode::WordBreak
        } else {
            WrapMode::None
        };
        let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
        for tab in &mut self.tabs {
            let _ = tab.editor.set_wrap_mode(mode, &mut measurer);
            tab.render_model = None;
        }
        let _ = save_config(&self.config);
    }

    pub fn apply_indent_settings(&mut self) {
        let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
        for tab in &mut self.tabs {
            let _ = tab
                .editor
                .set_tab_size(i32::from(self.config.editor.tab_size), &mut measurer);
            let _ = tab
                .editor
                .set_insert_spaces(self.config.editor.insert_spaces);
            tab.render_model = None;
        }
        let _ = save_config(&self.config);
    }

    pub fn request_close_tab(&mut self, idx: usize) {
        if self.tabs.get(idx).is_some_and(|t| t.dirty) {
            self.unsaved_prompt = Some(UnsavedClosePrompt {
                tab_index: idx,
                title: self.tabs[idx].title.clone(),
                is_remote: self.tabs[idx].source.is_remote(),
            });
        } else {
            self.close_tab_immediate(idx);
        }
    }

    pub fn close_tab_immediate(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.notify_lsp_closed(idx);
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.active_tab = None;
        } else if let Some(active) = self.active_tab {
            if active >= self.tabs.len() {
                self.active_tab = Some(self.tabs.len() - 1);
            } else if idx < active {
                self.active_tab = Some(active - 1);
            }
        }
    }

    // --- Universal Local & Remote LSP Orchestration ---

    pub fn workspace_roots_for_tab(&self, tab: &EditorTab, plugin: &ResolvedLspPlugin) -> Vec<String> {
        match &tab.source {
            TabSource::Remote(p) => {
                if !self.remote_workspace.is_empty() {
                    self.remote_workspace.folders.clone()
                } else {
                    vec![parent_remote_path(p)]
                }
            }
            TabSource::Local(p) => {
                if self.local_workspace.contains_path(&tab.path, false) {
                    self.local_workspace.folders.clone()
                } else if let Some(detected) = find_local_workspace_root(p, &plugin.root_markers) {
                    vec![detected.to_string_lossy().into_owned()]
                } else if !self.local_workspace.is_empty() {
                    self.local_workspace.folders.clone()
                } else {
                    vec![
                        p.parent()
                            .map(|d| d.to_string_lossy().into_owned())
                            .unwrap_or_else(|| ".".to_string()),
                    ]
                }
            }
            TabSource::Untitled { .. } => vec![".".to_string()],
        }
    }

    pub fn reload_plugins(&mut self) {
        let disabled: HashSet<String> = self.config.disabled_plugins.iter().cloned().collect();
        let mut ws_dirs = Vec::new();
        for folder in &self.local_workspace.folders {
            ws_dirs.push(PathBuf::from(folder).join(".yare").join("plugins"));
        }
        let app_plugins_dir = PluginRegistry::app_plugins_dir();
        self.plugins = PluginRegistry::discover_all(
            self.plugins_dir.as_deref(),
            &ws_dirs,
            app_plugins_dir.as_deref(),
            &disabled,
        );
        self.sync_syntax_and_theme();

        // Shut down any running LSP servers whose owning plugin was disabled or uninstalled
        let stale_keys: Vec<LspKey> = self
            .lsp_servers
            .keys()
            .filter(|(_, plugin_id)| {
                !self
                    .plugins
                    .get_plugin(plugin_id)
                    .is_some_and(|p| p.enabled && p.manifest.lsp.is_some())
            })
            .cloned()
            .collect();
        for key in stale_keys {
            if let Some(LspServerSlot::Ready { client, .. }) = self.lsp_servers.remove(&key) {
                self.rt.spawn(async move {
                    client.shutdown().await;
                });
            }
        }

        // Refresh highlighting & diagnostics on open tabs after plugin install/enable/disable
        for i in 0..self.tabs.len() {
            self.tabs[i].needs_highlight = true;
            if self.tab_lsp_binding(&self.tabs[i]).is_none() {
                self.tabs[i].lsp_opened = false;
                let _ = self.tabs[i]
                    .editor
                    .clear_highlights_layer(SpanLayer::Semantic);
                self.tabs[i].lsp_folding_active = false;
                if !self.tabs[i].diagnostics.is_empty() {
                    self.tabs[i].diagnostics.clear();
                    apply_diagnostics_to_tab(&mut self.tabs[i]);
                }
            } else {
                self.ensure_lsp_for_tab(i);
            }
        }
    }

    pub fn start_openvsx_search(&mut self, query: String, category: String) {
        self.plugin_form.openvsx_loading = true;
        self.plugin_form.openvsx_error = None;
        let base_url = self.config.openvsx_url.clone();
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let cat_opt = if category.trim().is_empty() {
                None
            } else {
                Some(category.as_str())
            };
            match search_openvsx(&base_url, &query, cat_opt, 25).await {
                Ok(res) => {
                    let _ = tx.send(AppEvent::OpenVsxSearchFinished {
                        total_size: res.total_size,
                        extensions: res.extensions,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::OpenVsxSearchFailed(format!("{err:#}")));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn start_openvsx_install(&mut self, ext: OpenVsxExtension) {
        let Some(dir) = self.plugins_dir.clone() else {
            self.show_toast("Unable to resolve platform plugins directory", true);
            return;
        };
        let id_key = ext.id.to_ascii_lowercase();
        if !self.plugin_form.installing_ids.insert(id_key) {
            return;
        }
        self.show_toast(format!("Downloading {} (.vsix)...", ext.display_name), false);

        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        let ext_id = ext.id.clone();
        let download_url = ext.download_url.clone();
        self.rt.spawn(async move {
            match download_vsix(&download_url).await {
                Ok(bytes) => {
                    let unpack = tokio::task::spawn_blocking(move || install_vsix_bytes(&dir, &bytes))
                        .await;
                    match unpack {
                        Ok(Ok((manifest, _))) => {
                            let first_theme_id = manifest.themes.first().map(|t| t.id.clone());
                            let _ = tx.send(AppEvent::VsixInstallFinished {
                                id: manifest.id,
                                name: manifest.name,
                                first_theme_id,
                            });
                        }
                        Ok(Err(err)) => {
                            let _ = tx.send(AppEvent::VsixInstallFailed {
                                id: ext_id,
                                error: format!("{err:#}"),
                            });
                        }
                        Err(join_err) => {
                            let _ = tx.send(AppEvent::VsixInstallFailed {
                                id: ext_id,
                                error: format!("unpack task panicked: {join_err}"),
                            });
                        }
                    }
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::VsixInstallFailed {
                        id: ext_id,
                        error: format!("{err:#}"),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn handle_plugins_panel_action(&mut self, action: PluginsPanelAction) {
        match action {
            PluginsPanelAction::Reload => {
                self.reload_plugins();
                self.show_toast(
                    format!("Reloaded {} extension(s)", self.plugins.plugins().len()),
                    false,
                );
            }
            PluginsPanelAction::ImportExtensionDialog => {
                self.spawn_file_dialog(DialogKind::ImportExtension);
            }
            PluginsPanelAction::OpenInstalledDetail(id) => {
                self.open_installed_extension_detail(&id);
            }
            PluginsPanelAction::OpenOpenVsxDetail(ext) => {
                self.open_openvsx_extension_detail(*ext);
            }
            PluginsPanelAction::ToggleEnabled { id, enabled } => {
                if enabled {
                    self.config.disabled_plugins.retain(|d| d != &id);
                } else if !self.config.disabled_plugins.contains(&id) {
                    self.config.disabled_plugins.push(id.clone());
                }
                let _ = save_config(&self.config);
                self.reload_plugins();
                let verb = if enabled { "Enabled" } else { "Disabled" };
                self.show_toast(format!("{verb} extension `{id}`"), false);
            }
            PluginsPanelAction::RemovePlugin { id, manifest_path } => {
                match remove_plugin_at(&manifest_path) {
                    Ok(()) => {
                        self.config.disabled_plugins.retain(|d| d != &id);
                        if self
                            .config
                            .active_theme
                            .as_deref()
                            .is_some_and(|tid| tid.starts_with(&format!("{id}::")))
                        {
                            self.config.active_theme = None;
                        }
                        let _ = save_config(&self.config);
                        self.reload_plugins();
                        self.show_toast(format!("Removed extension `{id}`"), false);
                    }
                    Err(err) => {
                        self.show_toast(format!("Failed to remove extension: {err:#}"), true);
                    }
                }
            }
            PluginsPanelAction::CreatePlugin(manifest) => {
                let Some(dir) = self.plugins_dir.clone() else {
                    self.plugin_form.error =
                        Some("Unable to resolve platform plugins directory.".to_string());
                    return;
                };
                match save_plugin_manifest(&dir, &manifest) {
                    Ok(_) => {
                        self.config.disabled_plugins.retain(|d| d != &manifest.id);
                        let _ = save_config(&self.config);
                        self.plugin_form.open = false;
                        self.plugin_form.error = None;
                        self.plugin_form.id.clear();
                        self.plugin_form.name.clear();
                        self.plugin_form.language_id.clear();
                        self.plugin_form.extensions.clear();
                        self.plugin_form.command.clear();
                        self.plugin_form.args.clear();
                        self.reload_plugins();
                        self.show_toast(format!("Installed plugin `{}`", manifest.name), false);
                    }
                    Err(err) => {
                        self.plugin_form.error = Some(format!("{err:#}"));
                    }
                }
            }
            PluginsPanelAction::EditManifest(manifest_path) => {
                self.open_local_file(manifest_path);
            }
            PluginsPanelAction::RestartLsp(plugin_id) => {
                self.restart_plugin_lsp(&plugin_id);
                self.show_toast(format!("Restarted LSP for `{plugin_id}`"), false);
            }
            PluginsPanelAction::InstallLspServer {
                plugin_id,
                plugin_name,
                command,
                interactive,
            } => {
                self.install_lsp_server(plugin_id, plugin_name, command, interactive);
            }
            PluginsPanelAction::OpenPluginsFolder => {
                if let Some(dir) = self.plugins_dir.clone() {
                    let _ = std::fs::create_dir_all(&dir);
                    open_directory_in_os(&dir);
                    self.show_toast(format!("Extensions folder: {}", dir.display()), false);
                }
            }
            PluginsPanelAction::ApplyTheme(theme_id) => {
                let label = theme_id
                    .as_deref()
                    .and_then(|id| {
                        self.plugins
                            .all_themes()
                            .into_iter()
                            .find(|th| th.id == id)
                            .map(|th| th.label)
                    })
                    .unwrap_or_else(|| "Minimal Default".to_string());
                // Persist empty string when user explicitly disables external themes so first-run
                // auto-selection does not override an intentional switch back to Minimal Default.
                self.config.active_theme = Some(theme_id.unwrap_or_default());
                let _ = save_config(&self.config);
                self.sync_syntax_and_theme();
                self.show_toast(format!("Applied theme: {label}"), false);
            }
            PluginsPanelAction::SaveExtensionLsp {
                ext_root,
                plugin_id,
                lsp,
            } => match save_extension_lsp_config(&ext_root, lsp.as_deref()) {
                Ok(_) => {
                    let auto_check_on = lsp.as_ref().is_some_and(|l| l.auto_check_updates);
                    let has_lsp = lsp.is_some();
                    self.reload_plugins();
                    self.restart_plugin_lsp(&plugin_id);
                    if has_lsp {
                        self.spawn_lsp_binary_check(&plugin_id);
                        if self.config.auto_check_lsp_updates
                            && auto_check_on
                            && !self.lsp_upstream_status.contains_key(&plugin_id)
                        {
                            self.spawn_lsp_upstream_check(&plugin_id);
                        }
                    }
                    let msg = if has_lsp {
                        format!("Saved external LSP config for `{plugin_id}`")
                    } else {
                        format!("Cleared LSP config for `{plugin_id}`")
                    };
                    self.show_toast(msg, false);
                }
                Err(err) => {
                    self.show_toast(format!("Failed to save yare-lsp.toml: {err:#}"), true);
                }
            },
            PluginsPanelAction::SearchOpenVsx { query, category } => {
                self.start_openvsx_search(query, category);
            }
            PluginsPanelAction::InstallOpenVsx(ext) => {
                self.start_openvsx_install(*ext);
            }
        }
    }

    pub fn open_installed_extension_detail(&mut self, plugin_id: &str) {
        let mut st = ExtensionDetailState {
            extension_id: plugin_id.to_string(),
            active_tab: ExtensionDetailTab::Details,
            local_readme: None,
            openvsx_stub: None,
            openvsx_details: None,
            loading_openvsx: false,
            openvsx_error: None,
            lsp_command: String::new(),
            lsp_args: String::new(),
            lsp_languages: String::new(),
            lsp_triggers: ".".to_string(),
            lsp_install_cmd: String::new(),
            lsp_binary_source: LspBinarySource::Auto,
            lsp_target_version: String::new(),
            lsp_auto_check_updates: true,
        };
        let has_lsp = self
            .plugins
            .get_plugin(plugin_id)
            .is_some_and(|p| p.manifest.lsp.is_some());
        populate_detail_from_installed(&mut st, self.plugins.get_plugin(plugin_id));
        self.extension_detail = Some(st);
        if has_lsp {
            let scope = if self.backend.is_some() {
                LspScope::Remote
            } else {
                LspScope::Local
            };
            if !self
                .lsp_binary_status
                .contains_key(&(scope, plugin_id.to_string()))
            {
                self.spawn_lsp_binary_check_for_scope(plugin_id, scope);
            }
        }
    }

    pub fn open_openvsx_extension_detail(&mut self, ext: OpenVsxExtension) {
        let ext_id = ext.id.clone();
        let ns = ext.namespace.clone();
        let name = ext.name.clone();
        let mut st = ExtensionDetailState {
            extension_id: ext_id.clone(),
            active_tab: ExtensionDetailTab::Details,
            local_readme: None,
            openvsx_stub: Some(ext),
            openvsx_details: None,
            loading_openvsx: true,
            openvsx_error: None,
            lsp_command: String::new(),
            lsp_args: String::new(),
            lsp_languages: String::new(),
            lsp_triggers: ".".to_string(),
            lsp_install_cmd: String::new(),
            lsp_binary_source: LspBinarySource::Auto,
            lsp_target_version: String::new(),
            lsp_auto_check_updates: true,
        };
        let installed = self
            .plugins
            .plugins()
            .iter()
            .find(|p| p.manifest.id.eq_ignore_ascii_case(&ext_id));
        populate_detail_from_installed(&mut st, installed);
        self.extension_detail = Some(st);

        let base_url = self.config.openvsx_url.clone();
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            match fetch_openvsx_details(&base_url, &ns, &name).await {
                Ok(details) => {
                    let _ = tx.send(AppEvent::OpenVsxDetailsLoaded {
                        extension_id: ext_id,
                        details: Box::new(details),
                    });
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::OpenVsxDetailsFailed {
                        extension_id: ext_id,
                        error: format!("{err:#}"),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn sync_extension_detail_from_installed(&mut self, plugin_id: &str) {
        let found = self
            .plugins
            .plugins()
            .iter()
            .find(|p| p.manifest.id.eq_ignore_ascii_case(plugin_id));
        if let Some(st) = &mut self.extension_detail {
            populate_detail_from_installed(st, found);
        }
    }

    pub fn handle_extension_detail_action(&mut self, act: ExtensionDetailAction) {
        match act {
            ExtensionDetailAction::Close => {
                self.extension_detail = None;
                self.pending_editor_focus = true;
            }
            ExtensionDetailAction::InstallOpenVsx(ext) => {
                self.start_openvsx_install(*ext);
            }
            ExtensionDetailAction::ToggleEnabled { id, enabled } => {
                self.handle_plugins_panel_action(PluginsPanelAction::ToggleEnabled { id, enabled });
            }
            ExtensionDetailAction::RemovePlugin { id, manifest_path } => {
                let was_openvsx = self
                    .extension_detail
                    .as_ref()
                    .is_some_and(|st| st.openvsx_stub.is_some() || st.openvsx_details.is_some());
                self.handle_plugins_panel_action(PluginsPanelAction::RemovePlugin {
                    id,
                    manifest_path,
                });
                if !was_openvsx {
                    self.extension_detail = None;
                }
            }
            ExtensionDetailAction::OpenManifest(path) => {
                self.extension_detail = None;
                self.open_local_file(path);
            }
            ExtensionDetailAction::OpenDirectory(dir) => {
                open_directory_in_os(&dir);
                self.show_toast(format!("Opened {}", dir.display()), false);
            }
            ExtensionDetailAction::ApplyTheme(theme_id) => {
                self.handle_plugins_panel_action(PluginsPanelAction::ApplyTheme(theme_id));
            }
            ExtensionDetailAction::SaveLspConfig {
                ext_root,
                plugin_id,
                lsp,
            } => {
                self.handle_plugins_panel_action(PluginsPanelAction::SaveExtensionLsp {
                    ext_root,
                    plugin_id: plugin_id.clone(),
                    lsp,
                });
                self.sync_extension_detail_from_installed(&plugin_id);
            }
            ExtensionDetailAction::RestartLsp(id) => {
                self.handle_plugins_panel_action(PluginsPanelAction::RestartLsp(id));
            }
            ExtensionDetailAction::ProbeEnvironment => {
                if self.backend.is_some() {
                    self.spawn_remote_env_probe();
                    self.show_toast("Probing remote host environment...", false);
                } else {
                    self.local_env = TargetEnvironment::local_current();
                    self.show_toast(
                        format!("Local environment: {}", self.local_env.summary_label()),
                        false,
                    );
                }
            }
            ExtensionDetailAction::CheckLspBinary(plugin_id) => {
                self.spawn_lsp_binary_check(&plugin_id);
            }
            ExtensionDetailAction::CheckUpstreamUpdate(plugin_id) => {
                self.spawn_lsp_upstream_check(&plugin_id);
            }
            ExtensionDetailAction::InstallLspServer {
                plugin_id,
                plugin_name,
                command,
                interactive,
            } => {
                self.install_lsp_server(plugin_id, plugin_name, command, interactive);
            }
            ExtensionDetailAction::UninstallLspSandbox {
                plugin_id,
                plugin_name,
            } => {
                self.uninstall_lsp_sandbox(plugin_id, plugin_name);
            }
        }
    }

    pub fn active_target_env(&self) -> &TargetEnvironment {
        if self.connection_info.is_some()
            && let Some(ref env) = self.remote_env
        {
            env
        } else {
            &self.local_env
        }
    }

    pub fn target_env_for_scope(&self, scope: LspScope) -> TargetEnvironment {
        match scope {
            LspScope::Remote => self.remote_env.clone().unwrap_or_else(|| {
                let info = self.connection_info.as_ref();
                TargetEnvironment::default_remote(
                    info.and_then(|i| i.remote_os.as_deref()),
                    info.and_then(|i| i.remote_arch.as_deref()),
                )
            }),
            LspScope::Local => self.local_env.clone(),
        }
    }

    pub fn spawn_remote_env_probe(&mut self) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let os_hint = self
            .remote_env
            .as_ref()
            .map(|e| e.os)
            .or_else(|| {
                self.connection_info
                    .as_ref()
                    .and_then(|i| i.remote_os.as_deref())
                    .map(yare_plugin::HostOs::parse_loose)
            });
        let probe_cmd = remote_probe_command(os_hint);
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(out) = backend.exec_command(probe_cmd, None).await {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if stdout.contains("YARE_OS=") {
                    let env = parse_remote_probe_output(&stdout);
                    let _ = tx.send(AppEvent::RemoteEnvProbed(env));
                    ctx.request_repaint();
                }
            }
        });
    }

    pub fn count_available_lsp_updates(&self) -> usize {
        let scope = if self.connection_info.is_some() {
            LspScope::Remote
        } else {
            LspScope::Local
        };
        let mut count = 0usize;
        for plugin in self.plugins.plugins() {
            if !plugin.enabled {
                continue;
            }
            let Some(lsp) = &plugin.manifest.lsp else {
                continue;
            };
            let Some(LspUpstreamStatus::Latest(info)) =
                self.lsp_upstream_status.get(&plugin.manifest.id)
            else {
                continue;
            };
            let Some(LspBinaryStatus::Probed(probe)) =
                self.lsp_binary_status.get(&(scope, plugin.manifest.id.clone()))
            else {
                continue;
            };
            if probe
                .active_version(lsp.binary_source)
                .is_some_and(|v| is_newer_version(v, &info.version))
            {
                count += 1;
            }
        }
        count
    }

    /// Runs automatic upstream version checks on client startup for all enabled plugins that
    /// opted into startup update checks (gated by the global master switch).
    pub fn spawn_startup_lsp_update_checks(&mut self) {
        if !self.config.auto_check_lsp_updates {
            return;
        }
        let targets: Vec<String> = self
            .plugins
            .plugins()
            .iter()
            .filter(|p| {
                p.enabled
                    && p.manifest
                        .lsp
                        .as_ref()
                        .is_some_and(|l| l.auto_check_updates && !l.install.is_empty())
            })
            .map(|p| p.manifest.id.clone())
            .collect();
        for plugin_id in targets {
            self.spawn_lsp_upstream_check(&plugin_id);
        }
    }

    /// Checks upstream versions only for enabled plugins that have not been queried yet.
    pub fn spawn_missing_lsp_update_checks(&mut self) {
        if !self.config.auto_check_lsp_updates {
            return;
        }
        let targets: Vec<String> = self
            .plugins
            .plugins()
            .iter()
            .filter(|p| {
                p.enabled
                    && !self.lsp_upstream_status.contains_key(&p.manifest.id)
                    && p.manifest
                        .lsp
                        .as_ref()
                        .is_some_and(|l| l.auto_check_updates && !l.install.is_empty())
            })
            .map(|p| p.manifest.id.clone())
            .collect();
        for plugin_id in targets {
            self.spawn_lsp_upstream_check(&plugin_id);
        }
    }

    pub fn spawn_lsp_upstream_check(&mut self, plugin_id: &str) {
        let Some(lsp_cfg) = self
            .plugins
            .get_plugin(plugin_id)
            .and_then(|p| p.manifest.lsp.clone())
        else {
            return;
        };
        let pid = plugin_id.to_string();
        self.lsp_upstream_status
            .insert(pid.clone(), LspUpstreamStatus::Checking);

        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let latest = match fetch_latest_lsp_version(&lsp_cfg).await {
                Ok(info) => info,
                Err(err) => {
                    tracing::debug!("Upstream LSP version check failed for {pid}: {err:#}");
                    None
                }
            };
            let _ = tx.send(AppEvent::LspUpstreamChecked {
                plugin_id: pid,
                latest,
            });
            ctx.request_repaint();
        });
    }

    pub fn spawn_all_lsp_binary_checks(&mut self, scope: LspScope) {
        let targets: Vec<String> = self
            .plugins
            .plugins()
            .iter()
            .filter(|p| p.enabled && p.manifest.lsp.is_some())
            .map(|p| p.manifest.id.clone())
            .collect();
        for plugin_id in targets {
            self.spawn_lsp_binary_check_for_scope(&plugin_id, scope);
        }
    }

    pub fn spawn_lsp_binary_check(&mut self, plugin_id: &str) {
        let scope = if self.backend.is_some() {
            LspScope::Remote
        } else {
            LspScope::Local
        };
        self.spawn_lsp_binary_check_for_scope(plugin_id, scope);
    }

    pub fn spawn_lsp_binary_check_for_scope(&mut self, plugin_id: &str, scope: LspScope) {
        let Some(lsp_cfg) = self
            .plugins
            .get_plugin(plugin_id)
            .and_then(|p| p.manifest.lsp.clone())
        else {
            return;
        };
        let env = self.target_env_for_scope(scope);
        let probe_cmd = lsp_cfg.dual_probe_command_for(plugin_id, &env);
        let key = (scope, plugin_id.to_string());
        self.lsp_binary_status
            .insert(key.clone(), LspBinaryStatus::Checking);

        let backend_opt = if scope == LspScope::Remote {
            self.backend.clone()
        } else {
            None
        };
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let stdout = match backend_opt {
                Some(backend) => backend
                    .exec_command(&probe_cmd, None)
                    .await
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default(),
                None => run_local_shell_command(&probe_cmd)
                    .await
                    .ok()
                    .map(|(_, stdout, _)| stdout)
                    .unwrap_or_default(),
            };
            let probe = parse_dual_binary_probe_output(&stdout);
            let _ = tx.send(AppEvent::LspBinaryChecked { key, probe });
            ctx.request_repaint();
        });
    }

    pub fn uninstall_lsp_sandbox(&mut self, plugin_id: String, plugin_name: String) {
        let Some(lsp_cfg) = self
            .plugins
            .get_plugin(&plugin_id)
            .and_then(|p| p.manifest.lsp.clone())
        else {
            return;
        };
        let is_remote = self.backend.is_some();
        let scope = if is_remote {
            LspScope::Remote
        } else {
            LspScope::Local
        };
        let env = self.target_env_for_scope(scope);
        let Some(cmd) = lsp_cfg.sandbox_uninstall_command_for(&plugin_id, &env) else {
            self.show_toast(
                format!("Unable to resolve sandbox directory for `{plugin_name}`"),
                true,
            );
            return;
        };
        if !self.installing_lsp_plugins.insert(plugin_id.clone()) {
            return;
        }
        let scope_label = if is_remote { "remote host" } else { "local machine" };
        self.show_toast(
            format!("Removing `{plugin_name}` sandbox on {scope_label}..."),
            false,
        );

        let backend_opt = if is_remote {
            self.backend.clone()
        } else {
            None
        };
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let (ok, detail) = match backend_opt {
                Some(backend) => match backend.exec_command(&cmd, None).await {
                    Ok(out) => {
                        let success = out.exit_status == Some(0);
                        let msg = if success {
                            "ok".to_string()
                        } else {
                            String::from_utf8_lossy(&out.stderr).trim().to_string()
                        };
                        (success, msg)
                    }
                    Err(err) => (false, format!("{err:#}")),
                },
                None => match run_local_shell_command(&cmd).await {
                    Ok((success, _, stderr)) => {
                        (success, if success { "ok".to_string() } else { stderr })
                    }
                    Err(err) => (false, format!("{err:#}")),
                },
            };
            let _ = tx.send(AppEvent::LspSandboxUninstalled {
                plugin_id,
                plugin_name,
                scope,
                ok,
                detail,
            });
            ctx.request_repaint();
        });
    }

    pub fn install_lsp_server(
        &mut self,
        plugin_id: String,
        plugin_name: String,
        command: String,
        interactive: bool,
    ) {
        if command.trim().is_empty() {
            return;
        }
        let is_remote = self.backend.is_some();
        if interactive {
            if is_remote {
                self.bottom_panel_tab = BottomPanelTab::Terminal;
                self.run_command_in_terminal(command);
                self.show_toast(
                    format!("Running `{plugin_name}` installer in remote terminal..."),
                    false,
                );
            } else {
                self.notifier.copy_text(command);
                self.show_toast(
                    format!("Copied interactive install command for `{plugin_name}` to clipboard"),
                    false,
                );
            }
            return;
        }

        if !self.installing_lsp_plugins.insert(plugin_id.clone()) {
            return;
        }
        let scope = if is_remote {
            LspScope::Remote
        } else {
            LspScope::Local
        };
        let scope_label = if is_remote { "remote host" } else { "local machine" };
        self.show_toast(
            format!("Installing `{plugin_name}` LSP on {scope_label}..."),
            false,
        );

        let backend_opt = if is_remote {
            self.backend.clone()
        } else {
            None
        };
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let (ok, detail) = match backend_opt {
                Some(backend) => match backend.exec_command(&command, None).await {
                    Ok(out) => {
                        let success = out.exit_status == Some(0);
                        let msg = if success {
                            "ok".to_string()
                        } else {
                            let stderr = String::from_utf8_lossy(&out.stderr);
                            let stdout = String::from_utf8_lossy(&out.stdout);
                            let tail = stderr
                                .lines()
                                .rev()
                                .chain(stdout.lines().rev())
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .unwrap_or("non-zero exit status");
                            format!("exit {:?}: {tail}", out.exit_status)
                        };
                        (success, msg)
                    }
                    Err(err) => (false, format!("{err:#}")),
                },
                None => match run_local_shell_command(&command).await {
                    Ok((success, stdout, stderr)) => {
                        let msg = if success {
                            "ok".to_string()
                        } else {
                            let tail = stderr
                                .lines()
                                .rev()
                                .chain(stdout.lines().rev())
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .unwrap_or("non-zero exit status");
                            tail.to_string()
                        };
                        (success, msg)
                    }
                    Err(err) => (false, format!("{err:#}")),
                },
            };
            let _ = tx.send(AppEvent::LspInstallFinished {
                plugin_id,
                plugin_name,
                scope,
                ok,
                detail,
            });
            ctx.request_repaint();
        });
    }

    pub fn restart_plugin_lsp(&mut self, plugin_id: &str) {
        let keys: Vec<LspKey> = self
            .lsp_servers
            .keys()
            .filter(|(_, pid)| pid == plugin_id)
            .cloned()
            .collect();
        for key in keys {
            if let Some(LspServerSlot::Ready { client, .. }) = self.lsp_servers.remove(&key) {
                self.rt.spawn(async move {
                    client.shutdown().await;
                });
            }
        }
        for i in 0..self.tabs.len() {
            if self.tab_lsp_binding(&self.tabs[i]).map(|(k, _, _)| k.1)
                == Some(plugin_id.to_string())
            {
                self.tabs[i].lsp_opened = false;
                self.tabs[i].lsp_folding_active = false;
                let _ = self.tabs[i]
                    .editor
                    .clear_highlights_layer(SpanLayer::Semantic);
                self.tabs[i].needs_highlight = true;
                self.ensure_lsp_for_tab(i);
            }
        }
    }

    pub fn tab_lsp_binding(&self, tab: &EditorTab) -> Option<(LspKey, String, ResolvedLspPlugin)> {
        let uri = tab.lsp_uri.clone()?;
        let plugin = self.plugins.resolve_lsp_for_path(&tab.path)?;
        let scope = if tab.source.is_remote() {
            LspScope::Remote
        } else {
            LspScope::Local
        };
        Some(((scope, plugin.plugin_id.clone()), uri, plugin))
    }

    pub fn reset_tabs_for_lsp_key(&mut self, key: &LspKey) {
        let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
        for i in 0..self.tabs.len() {
            if self.tab_lsp_binding(&self.tabs[i]).map(|(k, _, _)| k) == Some(key.clone()) {
                let tab = &mut self.tabs[i];
                tab.lsp_opened = false;
                tab.lsp_diagnostic_result_id = None;
                tab.pending_lsp_changes.clear();
                tab.lsp_force_full_sync = false;
                tab.lsp_semantic_result_id = None;
                tab.lsp_semantic_raw_data.clear();
                tab.lsp_inlay_hints.clear();
                tab.lsp_document_colors.clear();
                tab.lsp_viewport_enhancements_range = None;
                tab.code_lenses.clear();
                let _ = tab.editor.clear_highlights_layer(SpanLayer::Semantic);
                let _ = tab.editor.clear_inlay_hints(&mut measurer);
                let _ = tab.editor.clear_document_highlights();
                let _ = tab.editor.clear_links();
                let _ = tab.editor.clear_codelens(&mut measurer);
                if tab.lsp_folding_active {
                    tab.lsp_folding_active = false;
                    tab.needs_highlight = true;
                }
                tab.render_model = None;
            }
        }
    }

    /// Synchronizes all running LSP servers in `scope` when workspace folders change:
    /// - Adding/removing secondary folders uses `workspace/didChangeWorkspaceFolders` when supported.
    /// - Changing the primary workspace root or closing the workspace gracefully restarts affected
    ///   servers in the new `cwd`/`rootUri` so no stale project state leaks across workspaces.
    pub fn reconcile_lsp_for_workspace_change(
        &mut self,
        scope: LspScope,
        old_folders: &[String],
        new_folders: &[String],
    ) {
        if old_folders == new_folders {
            return;
        }
        let is_remote = scope == LspScope::Remote;
        let primary_changed = old_folders.first() != new_folders.first();
        let added: Vec<LspWorkspaceFolder> = new_folders
            .iter()
            .filter(|f| !old_folders.contains(f))
            .map(|f| LspWorkspaceFolder::from_path(f, is_remote))
            .collect();
        let removed: Vec<LspWorkspaceFolder> = old_folders
            .iter()
            .filter(|f| !new_folders.contains(f))
            .map(|f| LspWorkspaceFolder::from_path(f, is_remote))
            .collect();

        let keys: Vec<LspKey> = self
            .lsp_servers
            .keys()
            .filter(|(s, _)| *s == scope)
            .cloned()
            .collect();
        let mut restarted_any = false;
        for key in keys {
            let can_update_in_place = !primary_changed
                && !new_folders.is_empty()
                && matches!(
                    self.lsp_servers.get(&key),
                    Some(LspServerSlot::Ready { client, .. }) if client.supports_workspace_folders_change()
                );
            if can_update_in_place {
                if let Some(LspServerSlot::Ready {
                    client,
                    workspace_roots,
                    ..
                }) = self.lsp_servers.get_mut(&key)
                {
                    let _ = client.did_change_workspace_folders(&added, &removed);
                    *workspace_roots = new_folders.to_vec();
                }
            } else {
                self.lsp_progress.retain(|(k, _), _| k != &key);
                if let Some(LspServerSlot::Ready { client, .. }) = self.lsp_servers.remove(&key) {
                    self.rt.spawn(async move {
                        client.shutdown().await;
                    });
                } else {
                    self.lsp_servers.remove(&key);
                }
                self.reset_tabs_for_lsp_key(&key);
                restarted_any = true;
            }
        }

        if primary_changed || new_folders.is_empty() {
            self.workspace_diagnostics
                .retain(|(s, _), _| *s != scope);
            for tab in &mut self.tabs {
                if tab.source.is_remote() == is_remote {
                    tab.diagnostics.clear();
                    apply_diagnostics_to_tab(tab);
                }
            }
        }
        if restarted_any {
            for i in 0..self.tabs.len() {
                if self.tabs[i].source.is_remote() == is_remote {
                    self.ensure_lsp_for_tab(i);
                }
            }
        }
    }

    pub fn spawn_remote_project_root_probe(
        &mut self,
        tab_path: String,
        plugin_id: String,
        root_markers: Vec<String>,
        open_as_workspace: bool,
    ) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let probe_key = (tab_path.clone(), plugin_id.clone());
        if !open_as_workspace && !self.pending_remote_root_probes.insert(probe_key) {
            return;
        }
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let detected = resolve_remote_workspace_root(&backend, &tab_path, &root_markers).await;
            let root_dir = detected.unwrap_or_else(|| parent_remote_path(&tab_path));
            let _ = tx.send(AppEvent::RemoteProjectRootResolved {
                tab_path,
                plugin_id,
                root_dir,
                open_as_workspace,
            });
            ctx.request_repaint();
        });
    }

    pub fn attach_or_start_lsp_with_root(
        &mut self,
        key: LspKey,
        plugin: ResolvedLspPlugin,
        root_dir: String,
    ) {
        let scope = key.0;
        let is_remote = scope == LspScope::Remote;
        match self.lsp_servers.get_mut(&key) {
            None => {
                let mut roots = if is_remote {
                    self.remote_workspace.folders.clone()
                } else {
                    self.local_workspace.folders.clone()
                };
                if !roots.iter().any(|r| r == &root_dir) {
                    roots.push(root_dir);
                }
                self.start_lsp_server(key, plugin, roots);
            }
            Some(LspServerSlot::Ready {
                client,
                workspace_roots,
                ..
            }) => {
                if workspace_roots.iter().any(|r| r == &root_dir) {
                    return;
                }
                if client.supports_workspace_folders_change() {
                    let added = [LspWorkspaceFolder::from_path(&root_dir, is_remote)];
                    let _ = client.did_change_workspace_folders(&added, &[]);
                    workspace_roots.push(root_dir);
                } else {
                    let mut merged = workspace_roots.clone();
                    merged.push(root_dir);
                    if let Some(LspServerSlot::Ready { client, .. }) =
                        self.lsp_servers.remove(&key)
                    {
                        self.rt.spawn(async move {
                            client.shutdown().await;
                        });
                    }
                    self.reset_tabs_for_lsp_key(&key);
                    self.start_lsp_server(key, plugin, merged);
                }
            }
            Some(LspServerSlot::Starting { .. } | LspServerSlot::Failed(_)) => {}
        }
    }

    pub fn ensure_lsp_for_tab(&mut self, tab_idx: usize) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let Some((key, _, plugin)) = self.tab_lsp_binding(tab) else {
            return;
        };
        let is_remote = key.0 == LspScope::Remote;
        let tab_path = tab.path.clone();
        let tab_source = tab.source.clone();

        if let Some(slot) = self.lsp_servers.get(&key) {
            // If the server is already running for another root and this file lies outside its
            // workspace folders, dynamically attach this file's project root!
            if let LspServerSlot::Ready {
                workspace_roots, ..
            } = slot
            {
                let covered = workspace_roots
                    .iter()
                    .any(|r| path_is_within_root(&tab_path, r, is_remote));
                if !covered {
                    match &tab_source {
                        TabSource::Local(p) => {
                            let extra_root = find_local_workspace_root(p, &plugin.root_markers)
                                .or_else(|| p.parent().map(Path::to_path_buf))
                                .map(|d| d.to_string_lossy().into_owned())
                                .unwrap_or_else(|| ".".to_string());
                            self.attach_or_start_lsp_with_root(key, plugin, extra_root);
                        }
                        TabSource::Remote(p) => {
                            if !plugin.root_markers.is_empty() {
                                self.spawn_remote_project_root_probe(
                                    p.clone(),
                                    plugin.plugin_id.clone(),
                                    plugin.root_markers.clone(),
                                    false,
                                );
                            } else {
                                let extra_root = parent_remote_path(p);
                                self.attach_or_start_lsp_with_root(key, plugin, extra_root);
                            }
                        }
                        TabSource::Untitled { .. } => {}
                    }
                }
            }
            return;
        }

        if let TabSource::Remote(p) = &tab_source
            && !self.remote_workspace.contains_path(p, true)
            && !plugin.root_markers.is_empty()
        {
            self.spawn_remote_project_root_probe(
                p.clone(),
                plugin.plugin_id.clone(),
                plugin.root_markers.clone(),
                false,
            );
            return;
        }

        let roots = self.workspace_roots_for_tab(tab, &plugin);
        self.start_lsp_server(key, plugin, roots);
    }

    pub fn start_lsp_server(
        &mut self,
        key: LspKey,
        plugin: ResolvedLspPlugin,
        workspace_roots: Vec<String>,
    ) {
        let scope = key.0;
        let is_remote = scope == LspScope::Remote;
        let backend_opt = if is_remote {
            match self.backend.clone() {
                Some(b) => Some(b),
                None => return,
            }
        } else {
            None
        };
        let roots = if workspace_roots.is_empty() {
            vec![".".to_string()]
        } else {
            workspace_roots
        };
        let primary_root = roots[0].clone();
        let lsp_folders: Vec<LspWorkspaceFolder> = roots
            .iter()
            .map(|r| LspWorkspaceFolder::from_path(r, is_remote))
            .collect();

        self.lsp_servers.insert(
            key.clone(),
            LspServerSlot::Starting {
                plugin_name: plugin.plugin_name.clone(),
                workspace_roots: roots.clone(),
            },
        );

        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        let root_uri = path_to_uri(&primary_root, is_remote);
        let target_env = self.target_env_for_scope(scope);
        let display_cmd = plugin.command.clone();
        let launch_cmd = plugin.launch_command_for(&target_env);
        let server_name = plugin.plugin_name;
        let init_opts = plugin.initialization_options;
        let workspace_settings = plugin.settings;
        let extra_triggers = plugin.trigger_characters;

        self.rt.spawn(async move {
            let transport_res = match (&backend_opt, scope) {
                (Some(backend), LspScope::Remote) => {
                    LspTransport::spawn_remote(backend, &launch_cmd, Some(&primary_root)).await
                }
                (_, LspScope::Local) => LspTransport::spawn_local(&launch_cmd, Some(&primary_root)),
                _ => Err(anyhow::anyhow!("remote backend unavailable")),
            };

            let transport = match transport_res {
                Ok(t) => t,
                Err(err) => {
                    let _ = tx.send(AppEvent::LspServerFailed {
                        key,
                        error: format!("failed to launch `{display_cmd}`: {err:#}"),
                    });
                    ctx.request_repaint();
                    return;
                }
            };

            let (lsp_ev_tx, mut lsp_ev_rx) = mpsc::unbounded_channel::<LspEvent>();
            let tx_bridge = tx.clone();
            let ctx_bridge = ctx.clone();
            let server_name_log = server_name.clone();
            let exited_key = key.clone();
            let progress_key = key.clone();
            let refresh_key = key.clone();
            tokio::spawn(async move {
                while let Some(ev) = lsp_ev_rx.recv().await {
                    match ev {
                        LspEvent::Diagnostics { uri, diagnostics } => {
                            let _ = tx_bridge.send(AppEvent::LspDiagnostics {
                                scope,
                                uri,
                                diagnostics,
                            });
                            ctx_bridge.request_repaint();
                        }
                        LspEvent::Progress(progress) => {
                            let _ = tx_bridge.send(AppEvent::LspProgress {
                                key: progress_key.clone(),
                                progress,
                            });
                            ctx_bridge.request_repaint();
                        }
                        LspEvent::ApplyEdit(edit) => {
                            let _ = tx_bridge.send(AppEvent::LspWorkspaceEditReady {
                                scope,
                                edit,
                                toast: format!("{server_name_log} applied workspace edit"),
                            });
                            ctx_bridge.request_repaint();
                        }
                        LspEvent::Refresh(kind) => {
                            let _ = tx_bridge.send(AppEvent::LspRefresh {
                                key: refresh_key.clone(),
                                kind,
                            });
                            ctx_bridge.request_repaint();
                        }
                        LspEvent::Exited(_) => {
                            let _ = tx_bridge.send(AppEvent::LspServerExited {
                                key: exited_key.clone(),
                            });
                            ctx_bridge.request_repaint();
                            break;
                        }
                        LspEvent::LogMessage(msg) => {
                            tracing::debug!("LSP ({server_name_log}): {msg}");
                        }
                    }
                }
            });

            match LspClient::start(
                transport,
                &root_uri,
                lsp_folders,
                server_name.clone(),
                init_opts,
                workspace_settings,
                extra_triggers,
                lsp_ev_tx,
            )
            .await
            {
                Ok(client) => {
                    let _ = tx.send(AppEvent::LspServerReady {
                        key,
                        client,
                        server_name,
                        workspace_roots: roots,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AppEvent::LspServerFailed {
                        key,
                        error: format!("{err:#}"),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn ready_lsp_client(&self, tab: &EditorTab) -> Option<(LspKey, String, Arc<LspClient>)> {
        let (key, uri, _) = self.tab_lsp_binding(tab)?;
        if let Some(LspServerSlot::Ready { client, .. }) = self.lsp_servers.get(&key) {
            Some((key, uri, Arc::clone(client)))
        } else {
            None
        }
    }

    pub fn apply_workspace_diagnostics(
        &mut self,
        scope: LspScope,
        uri: &str,
        diagnostics: Vec<LspDiagnostic>,
    ) {
        let is_remote = scope == LspScope::Remote;
        let path = uri_to_path(uri, is_remote);
        if diagnostics.is_empty() {
            self.workspace_diagnostics.remove(&(scope, path.clone()));
        } else {
            self.workspace_diagnostics
                .insert((scope, path.clone()), diagnostics.clone());
        }
        for tab in &mut self.tabs {
            if tab.source.is_remote() == is_remote
                && (tab.lsp_uri.as_deref() == Some(uri)
                    || paths_equivalent(&tab.path, &path, is_remote))
            {
                tab.diagnostics = diagnostics.clone();
                apply_diagnostics_to_tab(tab);
            }
        }
    }

    pub fn notify_lsp_watched_files(
        &self,
        scope: LspScope,
        changes: &[(String, LspFileChangeType)],
    ) {
        if changes.is_empty() {
            return;
        }
        for ((s, _), slot) in &self.lsp_servers {
            if *s == scope
                && let LspServerSlot::Ready { client, .. } = slot
            {
                let _ = client.did_change_watched_files(changes);
            }
        }
    }

    pub fn sync_tabs_to_lsp(&mut self) {
        let mut need_repaint = false;
        for i in 0..self.tabs.len() {
            let Some((key, uri, plugin)) = self.tab_lsp_binding(&self.tabs[i]) else {
                continue;
            };
            let Some(LspServerSlot::Ready { client, .. }) = self.lsp_servers.get(&key) else {
                continue;
            };
            let client = Arc::clone(client);
            let tab = &mut self.tabs[i];
            if !tab.lsp_opened {
                if let Some(doc) = tab.editor.document() {
                    let text = doc.text_utf8();
                    if client
                        .did_open(&uri, &plugin.language_id, tab.lsp_version, &text)
                        .is_ok()
                    {
                        let line_count = doc.line_count() as u32;
                        let window = compute_lsp_viewport_window(tab, line_count);
                        tab.lsp_opened = true;
                        tab.lsp_dirty_sync = false;
                        tab.pending_lsp_changes.clear();
                        tab.lsp_force_full_sync = false;
                        tab.lsp_semantic_result_id = None;
                        tab.lsp_semantic_raw_data.clear();
                        tab.lsp_viewport_enhancements_range = Some(window);
                        spawn_lsp_document_enhancements(
                            &self.rt,
                            Arc::clone(&client),
                            key.0,
                            uri.clone(),
                            tab.lsp_version,
                            line_count,
                            window,
                            None,
                            tab.lsp_diagnostic_result_id.clone(),
                            self.event_tx.clone(),
                            self.notifier.clone(),
                        );
                    }
                }
            } else if tab.lsp_dirty_sync {
                let ready = tab
                    .last_lsp_edit_at
                    .map(|t| t.elapsed() >= Duration::from_millis(180))
                    .unwrap_or(true);
                if !ready {
                    need_repaint = true;
                    continue;
                }
                if send_tab_lsp_changes(&client, &uri, tab) {
                    let line_count = tab.editor.document().map(|d| d.line_count() as u32).unwrap_or(0);
                    let window = compute_lsp_viewport_window(tab, line_count);
                    tab.lsp_viewport_enhancements_range = Some(window);
                    spawn_lsp_document_enhancements(
                        &self.rt,
                        Arc::clone(&client),
                        key.0,
                        uri.clone(),
                        tab.lsp_version,
                        line_count,
                        window,
                        tab.lsp_semantic_result_id.clone(),
                        tab.lsp_diagnostic_result_id.clone(),
                        self.event_tx.clone(),
                        self.notifier.clone(),
                    );
                }
            }
        }
        if need_repaint {
            self.notifier
                .request_repaint_after(Duration::from_millis(190));
        }
    }

    pub fn flush_tab_lsp_sync(&mut self, tab_idx: usize) {
        let Some((key, uri, plugin)) = self
            .tabs
            .get(tab_idx)
            .and_then(|t| self.tab_lsp_binding(t))
        else {
            return;
        };
        let Some(LspServerSlot::Ready { client, .. }) = self.lsp_servers.get(&key) else {
            return;
        };
        let client = Arc::clone(client);
        let tab = &mut self.tabs[tab_idx];
        if !tab.lsp_opened {
            if let Some(doc) = tab.editor.document() {
                let text = doc.text_utf8();
                let _ = client.did_open(&uri, &plugin.language_id, tab.lsp_version, &text);
                tab.lsp_opened = true;
                tab.lsp_dirty_sync = false;
                tab.pending_lsp_changes.clear();
                tab.lsp_force_full_sync = false;
            }
        } else if tab.lsp_dirty_sync {
            let _ = send_tab_lsp_changes(&client, &uri, tab);
        }
    }

    pub fn notify_lsp_saved(&mut self, tab_idx: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let prev_diag_id = tab.lsp_diagnostic_result_id.clone();
        if let Some((key, uri, client)) = self.ready_lsp_client(tab) {
            let text_opt = if client.save_include_text() {
                tab.editor.document().map(Document::text_utf8)
            } else {
                None
            };
            let _ = client.did_save(&uri, text_opt.as_deref());
            if client.supports_pull_diagnostics() {
                spawn_lsp_pull_diagnostics(
                    &self.rt,
                    Arc::clone(&client),
                    key.0,
                    uri,
                    prev_diag_id,
                    self.event_tx.clone(),
                    self.notifier.clone(),
                );
            }
        }
    }

    pub fn notify_lsp_closed(&mut self, tab_idx: usize) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        if tab.lsp_opened
            && let Some((_, uri, client)) = self.ready_lsp_client(tab)
        {
            let _ = client.did_close(&uri);
        }
    }

    pub fn shutdown_lsp_scope(&mut self, scope: LspScope) {
        self.lsp_progress.retain(|((s, _), _), _| *s != scope);
        let keys: Vec<LspKey> = self
            .lsp_servers
            .keys()
            .filter(|(s, _)| *s == scope)
            .cloned()
            .collect();
        for key in keys {
            if let Some(LspServerSlot::Ready { client, .. }) = self.lsp_servers.remove(&key) {
                self.rt.spawn(async move {
                    client.shutdown().await;
                });
            }
        }
    }

    pub fn collect_snippet_completions(&self, language_id: Option<&str>) -> Vec<LspCompletionItem> {
        let Some(lang_id) = language_id else {
            return Vec::new();
        };
        let snippets: Vec<LoadedSnippet> = self.plugins.snippets_for_language(lang_id);
        let mut items = Vec::new();
        for snip in snippets {
            let expanded = strip_vscode_snippet_placeholders(&snip.body);
            for prefix in snip.prefixes {
                items.push(LspCompletionItem {
                    label: prefix.clone(),
                    kind: Some(15), // LSP CompletionItemKind::Snippet
                    detail: Some(format!("Snippet · {}", snip.name)),
                    documentation: snip.description.clone(),
                    insert_text: expanded.clone(),
                    filter_text: prefix.clone(),
                    sort_text: format!("zz_{prefix}"),
                    text_edit: None,
                    additional_text_edits: Vec::new(),
                    is_snippet: true,
                    raw_snippet: Some(snip.body.clone()),
                    raw_item: None,
                });
            }
        }
        items
    }

    pub fn request_lsp_completion(
        &mut self,
        tab_idx: usize,
        line: usize,
        col: usize,
        trigger: Option<String>,
        is_manual: bool,
    ) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let tab_path = tab.path.clone();
        let lang_id = tab.language_id.clone();
        let Some((_, uri, client)) = self.ready_lsp_client(tab) else {
            if trigger.is_none() {
                let snippets = self.collect_snippet_completions(lang_id.as_deref());
                let prefix = extract_identifier_prefix(tab);
                let has_match = if is_manual {
                    !snippets.is_empty()
                } else {
                    !prefix.is_empty()
                        && snippets.iter().any(|s| {
                            s.filter_text
                                .to_ascii_lowercase()
                                .starts_with(&prefix.to_ascii_lowercase())
                        })
                };
                if has_match {
                    self.completion.open = true;
                    self.completion.tab_path = tab_path;
                    self.completion.anchor_line = line;
                    self.completion.anchor_col = col;
                    self.completion.items = snippets;
                    self.completion.selected = 0;
                } else if is_manual {
                    self.show_toast(
                        "No LSP or snippets extension active for this file",
                        false,
                    );
                }
            }
            return;
        };

        self.completion.request_seq += 1;
        let seq = self.completion.request_seq;
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(items) = client
                .completion(&uri, line as u32, col as u32, trigger.as_deref())
                .await
            {
                let _ = tx.send(AppEvent::LspCompletions {
                    request_seq: seq,
                    tab_path,
                    line,
                    col,
                    items,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn request_lsp_hover(&mut self, tab_idx: usize, line: usize, col: usize, from_mouse: bool) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let tab_path = tab.path.clone();
        let is_remote = tab.source.is_remote();
        let diag_msgs: Vec<(LspSeverity, String)> = tab
            .diagnostics
            .iter()
            .filter(|d| d.range.start.line as usize <= line && line <= d.range.end.line as usize)
            .map(|d| (d.severity, format_diagnostic_with_related(d, is_remote)))
            .collect();

        let Some((_, uri, client)) = self.ready_lsp_client(tab) else {
            if !diag_msgs.is_empty() {
                self.hover.open = true;
                self.hover.tab_path = tab_path;
                self.hover.line = line;
                self.hover.col = col;
                self.hover.contents.clear();
                self.hover.diagnostics = diag_msgs;
                self.hover.from_mouse = from_mouse;
                self.hover.popup_rect = None;
            }
            return;
        };

        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let hover = client.hover(&uri, line as u32, col as u32).await.ok().flatten();
            let _ = tx.send(AppEvent::LspHoverResult {
                tab_path,
                line,
                col,
                from_mouse,
                hover,
            });
            ctx.request_repaint();
        });
    }

    pub fn request_lsp_definition(&mut self, tab_idx: usize, line: usize, col: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let Some(((scope, _), uri, client)) = self.ready_lsp_client(tab) else {
            self.show_toast("LSP not ready for Go to Definition", false);
            return;
        };
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            match client.goto_definition(&uri, line as u32, col as u32).await {
                Ok(locations) => {
                    let _ = tx.send(AppEvent::LspDefinitionResult { scope, locations });
                    ctx.request_repaint();
                }
                Err(err) => {
                    tracing::debug!("LSP goto_definition error: {err:#}");
                }
            }
        });
    }

    pub fn request_lsp_format(&mut self, tab_idx: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let tab_path = tab.path.clone();
        let selection_range = tab
            .editor
            .selection_range()
            .filter(|r| r.start != r.end)
            .map(|r| LspRange {
                start: LspPosition {
                    line: r.start.line.max(0) as u32,
                    character: r.start.column.max(0) as u32,
                },
                end: LspPosition {
                    line: r.end.line.max(0) as u32,
                    character: r.end.column.max(0) as u32,
                },
            });
        let Some((_, uri, client)) = self.ready_lsp_client(tab) else {
            self.show_toast("LSP not ready for Format Document", false);
            return;
        };
        let use_range = selection_range.is_some() && client.supports_range_formatting();
        if !use_range && !client.supports_formatting() {
            self.show_toast(
                format!("{} does not advertise document formatting", client.server_name()),
                false,
            );
            return;
        }
        let tab_size = self.config.editor.tab_size;
        let insert_spaces = self.config.editor.insert_spaces;
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let res = if let (true, Some(range)) = (use_range, selection_range) {
                client.format_range(&uri, range, tab_size, insert_spaces).await
            } else {
                client.format_document(&uri, tab_size, insert_spaces).await
            };
            if let Ok(edits) = res {
                let _ = tx.send(AppEvent::LspFormatResult { tab_path, edits });
                ctx.request_repaint();
            }
        });
    }

    pub fn apply_completion_item(&mut self, tab_idx: usize, item: LspCompletionItem) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let tab_path = tab.path.clone();
        let resolve_client = if item.additional_text_edits.is_empty() && item.raw_item.is_some() {
            self.ready_lsp_client(tab)
                .filter(|(_, _, c)| c.supports_completion_resolve())
                .map(|(_, _, c)| c)
        } else {
            None
        };
        let additional_edits = item.additional_text_edits;
        let raw_item = item.raw_item;

        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return;
        };
        let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
        let pos = tab.editor.cursor_position();
        let cur_line = pos.line.max(0) as usize;
        let cur_col = pos.column.max(0) as usize;
        let (start_line, start_col, end_line, end_col, plain_text) = if let Some(edit) = item.text_edit {
            // If the user kept typing identifier characters while the completion popup was open,
            // extend the single-line replacement end column to the live cursor position so typed
            // suffix characters are replaced cleanly instead of duplicated!
            let end_col = if edit.range.start.line as usize == cur_line
                && edit.range.end.line as usize == cur_line
            {
                (edit.range.end.character as usize).max(cur_col)
            } else {
                edit.range.end.character as usize
            };
            (
                edit.range.start.line as usize,
                edit.range.start.character as usize,
                edit.range.end.line as usize,
                end_col,
                edit.new_text,
            )
        } else {
            let prefix_len = extract_identifier_prefix(tab).encode_utf16().count();
            let start_col = cur_col.saturating_sub(prefix_len);
            (cur_line, start_col, cur_line, cur_col, item.insert_text)
        };
        let applied = if item.is_snippet
            && let Some(raw_snip) = item.raw_snippet.as_deref()
            && raw_snip.contains('$')
        {
            if start_line != end_line || start_col != end_col {
                let _ = tab.editor.set_selection(
                    start_line,
                    start_col,
                    end_line,
                    end_col,
                    &mut measurer,
                );
            } else {
                let _ = tab.editor.goto_position(start_line, start_col, &mut measurer);
            }
            let normalized = normalize_snippet_for_sweeteditor(raw_snip);
            tab.editor.insert_snippet(&normalized, &mut measurer)
        } else {
            tab.editor.replace_text(
                start_line,
                start_col,
                end_line,
                end_col,
                &plain_text,
                &mut measurer,
            )
        };
        if let Ok(res) = applied {
            tab.dirty = true;
            tab.needs_highlight = true;
            tab.last_edit_at = Some(Instant::now());
            tab.lsp_dirty_sync = true;
            tab.last_lsp_edit_at = Some(Instant::now());
            if res.text_changes.is_empty() {
                tab.lsp_force_full_sync = true;
            } else {
                tab.pending_lsp_changes.extend(res.text_changes);
            }
            tab.render_model = None;
            tab.cursor_blink_epoch = Instant::now();
            tab.ensure_cursor_comfort = true;
            if tab.sweetline_session.is_some()
                && let Some(full) = tab.editor.document().map(|d| d.text_utf8())
                && let Some(session) = tab.sweetline_session.as_mut()
            {
                let _ = session.reset_full_text(&full);
                tab.sweetline_viewport_dirty = true;
            }

            if !additional_edits.is_empty() {
                self.apply_additional_text_edits_preserving_caret(tab_idx, &additional_edits);
            } else if let (Some(client), Some(raw)) = (resolve_client, raw_item) {
                let tx = self.event_tx.clone();
                let ctx = self.notifier.clone();
                self.rt.spawn(async move {
                    if let Ok(resolved) = client.resolve_completion_item(&raw).await
                        && !resolved.additional_text_edits.is_empty()
                    {
                        let _ = tx.send(AppEvent::LspAdditionalEdits {
                            tab_path,
                            edits: resolved.additional_text_edits,
                        });
                        ctx.request_repaint();
                    }
                });
            }
        }
    }

    pub fn apply_additional_text_edits_preserving_caret(
        &mut self,
        tab_idx: usize,
        edits: &[LspTextEdit],
    ) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let prev_pos = tab.editor.cursor_position();
        let mut target_line = prev_pos.line.max(0) as isize;
        let target_col = prev_pos.column.max(0) as usize;
        for e in edits {
            if (e.range.end.line as isize) < target_line {
                let removed_lines = (e.range.end.line - e.range.start.line) as isize;
                let added_lines = e.new_text.matches('\n').count() as isize;
                target_line += added_lines - removed_lines;
            }
        }
        self.apply_text_edits(tab_idx, edits);
        if let Some(tab) = self.tabs.get_mut(tab_idx) {
            let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
            let _ = tab
                .editor
                .goto_position(target_line.max(0) as usize, target_col, &mut measurer);
            tab.render_model = None;
        }
    }

    pub fn apply_workspace_edit(&mut self, scope: LspScope, edit: LspWorkspaceEdit, toast: String) {
        let is_remote = scope == LspScope::Remote;
        let mut open_touched = 0usize;
        let mut local_unopened_touched = 0usize;
        let mut remote_unopened: Vec<(String, String, Vec<LspTextEdit>)> = Vec::new();
        let mut watched_changes: Vec<(String, LspFileChangeType)> = Vec::new();

        for (uri, edits) in edit.changes {
            if edits.is_empty() {
                continue;
            }
            let path = uri_to_path(&uri, is_remote);
            if let Some(tab_idx) = self.tabs.iter().position(|t| {
                t.source.is_remote() == is_remote
                    && (t.lsp_uri.as_deref() == Some(uri.as_str())
                        || paths_equivalent(&t.path, &path, is_remote))
            }) {
                self.apply_text_edits(tab_idx, &edits);
                open_touched += 1;
            } else if !is_remote {
                if let Ok(src) = std::fs::read_to_string(&path) {
                    let updated = apply_text_edits_to_string(&src, &edits);
                    if std::fs::write(&path, updated.as_bytes()).is_ok() {
                        local_unopened_touched += 1;
                        watched_changes.push((uri, LspFileChangeType::Changed));
                    }
                }
            } else {
                remote_unopened.push((path, uri, edits));
            }
        }

        if !watched_changes.is_empty() {
            self.notify_lsp_watched_files(LspScope::Local, &watched_changes);
        }

        if !remote_unopened.is_empty()
            && let Some(backend) = self.backend.clone()
        {
            let tx = self.event_tx.clone();
            let ctx = self.notifier.clone();
            let total_open = open_touched;
            let toast_clone = toast.clone();
            self.rt.spawn(async move {
                let mut updated_remote = 0usize;
                let mut remote_watched = Vec::new();
                for (path, uri, edits) in remote_unopened {
                    if let Ok(bytes) = backend.read_file(&path).await {
                        let src = String::from_utf8_lossy(&bytes);
                        let updated = apply_text_edits_to_string(&src, &edits);
                        if backend.write_file(&path, updated.as_bytes()).await.is_ok() {
                            updated_remote += 1;
                            remote_watched.push((uri, LspFileChangeType::Changed));
                        }
                    }
                }
                if !remote_watched.is_empty() {
                    let _ = tx.send(AppEvent::FsMutationDone {
                        parent_dir: String::new(),
                        message: format!(
                            "{toast_clone} ({} file(s) updated)",
                            total_open + updated_remote
                        ),
                        watched_changes: remote_watched,
                    });
                } else {
                    let _ = tx.send(AppEvent::RemoteWorkspaceEditDone {
                        message: format!("{toast_clone} ({total_open} open file(s) updated)"),
                    });
                }
                ctx.request_repaint();
            });
            return;
        }

        let total = open_touched + local_unopened_touched;
        if total > 0 {
            self.show_toast(format!("{toast} ({total} file(s) updated)"), false);
        }
    }

    pub fn request_lsp_signature_help(
        &mut self,
        tab_idx: usize,
        line: usize,
        col: usize,
        trigger: Option<String>,
        is_retrigger: bool,
    ) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let tab_path = tab.path.clone();
        let Some((_, uri, client)) = self.ready_lsp_client(tab) else {
            return;
        };
        if !client.supports_signature_help() {
            return;
        }
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(help) = client
                .signature_help(&uri, line as u32, col as u32, trigger.as_deref(), is_retrigger)
                .await
            {
                let _ = tx.send(AppEvent::LspSignatureHelpResult {
                    tab_path,
                    line,
                    col,
                    help,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn request_lsp_code_actions(&mut self, tab_idx: usize, line: usize, col: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let tab_path = tab.path.clone();
        let range = tab
            .editor
            .selection_range()
            .filter(|r| r.start != r.end)
            .map(|r| LspRange {
                start: LspPosition {
                    line: r.start.line.max(0) as u32,
                    character: r.start.column.max(0) as u32,
                },
                end: LspPosition {
                    line: r.end.line.max(0) as u32,
                    character: r.end.column.max(0) as u32,
                },
            })
            .unwrap_or(LspRange {
                start: LspPosition {
                    line: line as u32,
                    character: col as u32,
                },
                end: LspPosition {
                    line: line as u32,
                    character: col as u32,
                },
            });
        let diags: Vec<LspDiagnostic> = tab
            .diagnostics
            .iter()
            .filter(|d| d.range.end.line >= range.start.line && d.range.start.line <= range.end.line)
            .cloned()
            .collect();

        let Some((_, uri, client)) = self.ready_lsp_client(tab) else {
            self.show_toast("LSP not ready for Code Actions", false);
            return;
        };
        if !client.supports_code_action() {
            self.show_toast(
                format!("{} does not advertise code actions", client.server_name()),
                false,
            );
            return;
        }
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(actions) = client.code_actions(&uri, range, &diags).await {
                let _ = tx.send(AppEvent::LspCodeActionsResult {
                    tab_path,
                    line,
                    col,
                    actions,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn execute_code_action(&mut self, tab_idx: usize, action: LspCodeAction) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let scope = if tab.source.is_remote() {
            LspScope::Remote
        } else {
            LspScope::Local
        };
        let title = action.title.clone();
        if let Some(edit) = action.edit {
            self.apply_workspace_edit(scope, edit, format!("Applied `{title}`"));
            return;
        }
        if let Some(raw) = action.raw_action
            && let Some((_, _, client)) = self.ready_lsp_client(tab)
            && client.supports_code_action_resolve()
        {
            let tx = self.event_tx.clone();
            let ctx = self.notifier.clone();
            self.rt.spawn(async move {
                if let Ok(Some(resolved)) = client.resolve_code_action(&raw).await
                    && let Some(edit) = resolved.edit
                {
                    let _ = tx.send(AppEvent::LspWorkspaceEditReady {
                        scope,
                        edit,
                        toast: format!("Applied `{title}`"),
                    });
                    ctx.request_repaint();
                }
            });
        }
    }

    pub fn request_lsp_prepare_rename(&mut self, tab_idx: usize, line: usize, col: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let fallback_ident = extract_identifier_prefix(tab);
        let Some((key, uri, client)) = self.ready_lsp_client(tab) else {
            self.show_toast("LSP not ready for Rename", false);
            return;
        };
        if !client.supports_rename() {
            self.show_toast(
                format!("{} does not advertise rename", client.server_name()),
                false,
            );
            return;
        }
        let scope = key.0;
        if !client.supports_prepare_rename() {
            self.rename_modal = RenameModalState {
                open: true,
                tab_idx,
                scope: Some(scope),
                uri,
                line,
                col,
                new_name: fallback_ident,
                request_focus: true,
            };
            return;
        }
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            match client.prepare_rename(&uri, line as u32, col as u32).await {
                Ok(Some(prep)) => {
                    let placeholder = prep.placeholder.unwrap_or(fallback_ident);
                    let _ = tx.send(AppEvent::LspPrepareRenameResult {
                        tab_idx,
                        scope,
                        uri,
                        line,
                        col,
                        placeholder,
                    });
                }
                Ok(None) => {
                    let _ = tx.send(AppEvent::RemoteWorkspaceEditDone {
                        message: "Cannot rename symbol at cursor".to_string(),
                    });
                }
                Err(_) => {
                    let _ = tx.send(AppEvent::LspPrepareRenameResult {
                        tab_idx,
                        scope,
                        uri,
                        line,
                        col,
                        placeholder: fallback_ident,
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn submit_lsp_rename(&mut self, new_name: String) {
        let tab_idx = self.rename_modal.tab_idx;
        let uri = self.rename_modal.uri.clone();
        let line = self.rename_modal.line;
        let col = self.rename_modal.col;
        let Some(scope) = self.rename_modal.scope else {
            return;
        };
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let Some((_, _, client)) = self.ready_lsp_client(tab) else {
            return;
        };
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(Some(edit)) = client
                .rename(&uri, line as u32, col as u32, &new_name)
                .await
            {
                let _ = tx.send(AppEvent::LspWorkspaceEditReady {
                    scope,
                    edit,
                    toast: format!("Renamed symbol to `{new_name}`"),
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn request_lsp_references(&mut self, tab_idx: usize, line: usize, col: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let Some((key, uri, client)) = self.ready_lsp_client(tab) else {
            self.show_toast("LSP not ready for Find References", false);
            return;
        };
        if !client.supports_references() {
            self.show_toast(
                format!("{} does not advertise references", client.server_name()),
                false,
            );
            return;
        }
        let scope = key.0;
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(locations) = client
                .references(&uri, line as u32, col as u32, true)
                .await
            {
                let _ = tx.send(AppEvent::LspReferencesResult {
                    scope,
                    title: "References".to_string(),
                    locations,
                    jump_if_single: false,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn request_lsp_implementation(&mut self, tab_idx: usize, line: usize, col: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let Some((key, uri, client)) = self.ready_lsp_client(tab) else {
            return;
        };
        if !client.supports_implementation() {
            self.show_toast(
                format!("{} does not advertise implementations", client.server_name()),
                false,
            );
            return;
        }
        let scope = key.0;
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(locations) = client
                .goto_implementation(&uri, line as u32, col as u32)
                .await
            {
                let _ = tx.send(AppEvent::LspReferencesResult {
                    scope,
                    title: "Implementations".to_string(),
                    locations,
                    jump_if_single: true,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn request_lsp_type_definition(&mut self, tab_idx: usize, line: usize, col: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let Some((key, uri, client)) = self.ready_lsp_client(tab) else {
            return;
        };
        if !client.supports_type_definition() {
            self.show_toast(
                format!("{} does not advertise type definition", client.server_name()),
                false,
            );
            return;
        }
        let scope = key.0;
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(locations) = client
                .goto_type_definition(&uri, line as u32, col as u32)
                .await
            {
                let _ = tx.send(AppEvent::LspReferencesResult {
                    scope,
                    title: "Type Definition".to_string(),
                    locations,
                    jump_if_single: true,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn request_lsp_document_symbols(&mut self, tab_idx: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let tab_path = tab.path.clone();
        let Some((_, uri, client)) = self.ready_lsp_client(tab) else {
            self.show_toast("LSP not ready for Document Symbols", false);
            return;
        };
        if !client.supports_document_symbol() {
            self.show_toast(
                format!("{} does not advertise document symbols", client.server_name()),
                false,
            );
            return;
        }
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(symbols) = client.document_symbols(&uri).await {
                let _ = tx.send(AppEvent::LspDocumentSymbolsResult { tab_path, symbols });
                ctx.request_repaint();
            }
        });
    }

    pub fn open_workspace_symbols(&mut self) {
        let preferred_scope = if let Some(tab) = self.active_tab.and_then(|i| self.tabs.get(i)) {
            if tab.source.is_remote() {
                LspScope::Remote
            } else {
                LspScope::Local
            }
        } else if self.explorer_mode == ExplorerMode::Remote && self.backend.is_some() {
            LspScope::Remote
        } else {
            LspScope::Local
        };
        let has_ready = |scope: LspScope| {
            self.lsp_servers.iter().any(|((s, _), slot)| {
                *s == scope
                    && matches!(slot, LspServerSlot::Ready { client, .. } if client.supports_workspace_symbol())
            })
        };
        let scope = if has_ready(preferred_scope) {
            preferred_scope
        } else {
            let alt = match preferred_scope {
                LspScope::Local => LspScope::Remote,
                LspScope::Remote => LspScope::Local,
            };
            if has_ready(alt) {
                alt
            } else {
                self.show_toast("No active LSP server advertises Workspace Symbols", false);
                return;
            }
        };
        self.workspace_symbol = WorkspaceSymbolState {
            open: true,
            scope: Some(scope),
            query: String::new(),
            last_queried: String::new(),
            query_changed_at: None,
            results: Vec::new(),
            selected: 0,
            request_focus: true,
        };
        self.dispatch_workspace_symbol_query(scope, String::new());
    }

    pub fn dispatch_workspace_symbol_query(&mut self, scope: LspScope, query: String) {
        let clients: Vec<Arc<LspClient>> = self
            .lsp_servers
            .iter()
            .filter_map(|((s, _), slot)| {
                if *s == scope
                    && let LspServerSlot::Ready { client, .. } = slot
                    && client.supports_workspace_symbol()
                {
                    Some(Arc::clone(client))
                } else {
                    None
                }
            })
            .collect();
        self.workspace_symbol.last_queried = query.clone();
        self.workspace_symbol.results.clear();
        self.workspace_symbol.selected = 0;
        for client in clients {
            let q = query.clone();
            let tx = self.event_tx.clone();
            let ctx = self.notifier.clone();
            self.rt.spawn(async move {
                if let Ok(symbols) = client.workspace_symbols(&q).await {
                    let _ = tx.send(AppEvent::LspWorkspaceSymbolsResult {
                        scope,
                        query: q,
                        symbols,
                    });
                    ctx.request_repaint();
                }
            });
        }
    }

    pub fn open_document_link_target(&mut self, tab_idx: usize, target: String) {
        let is_remote = self
            .tabs
            .get(tab_idx)
            .is_some_and(|t| t.source.is_remote());
        if let Some((path, line, col)) = parse_file_link_target(&target, is_remote) {
            self.jump_to_location(path, is_remote, line, col);
            return;
        }
        if target.starts_with("http://") || target.starts_with("https://") {
            let spawn_res = {
                #[cfg(target_os = "windows")]
                {
                    std::process::Command::new("cmd")
                        .args(["/C", "start", "", &target])
                        .spawn()
                }
                #[cfg(target_os = "macos")]
                {
                    std::process::Command::new("open").arg(&target).spawn()
                }
                #[cfg(all(unix, not(target_os = "macos")))]
                {
                    std::process::Command::new("xdg-open").arg(&target).spawn()
                }
            };
            match spawn_res {
                Ok(_) => self.show_toast(format!("Opened link: {target}"), false),
                Err(e) => self.show_toast(format!("Failed to open `{target}`: {e}"), true),
            }
            return;
        }
        self.show_toast(format!("Link target: {target}"), false);
    }

    pub fn handle_codelens_click(&mut self, tab_idx: usize, command_id: i32) {
        if command_id <= 0 {
            return;
        }
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let Some(lens) = tab.code_lenses.get((command_id - 1) as usize).cloned() else {
            return;
        };
        let title = lens.title.clone().unwrap_or_default();
        let line = lens.range.start.line as usize;
        let col = lens.range.start.character as usize;

        if let Some(cmd) = lens.command.clone() {
            let lower = cmd.to_ascii_lowercase();
            if lower.contains("showreference") || lower.contains("findreference") {
                self.request_lsp_references(tab_idx, line, col);
                return;
            }
            if let Some((_, _, client)) = self.ready_lsp_client(tab)
                && client.supports_execute_command()
            {
                let args = lens.arguments;
                let tx = self.event_tx.clone();
                let ctx = self.notifier.clone();
                self.rt.spawn(async move {
                    let message = match client.execute_command(&cmd, &args).await {
                        Ok(_) => format!("Executed CodeLens `{title}`"),
                        Err(err) => format!("CodeLens `{cmd}` failed: {err}"),
                    };
                    let _ = tx.send(AppEvent::RemoteWorkspaceEditDone { message });
                    ctx.request_repaint();
                });
                return;
            }
            if title.to_ascii_lowercase().contains("reference") {
                self.request_lsp_references(tab_idx, line, col);
                return;
            }
            self.show_toast(format!("CodeLens command `{cmd}` ({title})"), false);
        } else if title.to_ascii_lowercase().contains("reference") {
            self.request_lsp_references(tab_idx, line, col);
        } else if !title.is_empty() {
            self.show_toast(format!("CodeLens: {title}"), false);
        }
    }

    pub fn handle_lsp_refresh(&mut self, key: &LspKey, kind: LspRefreshKind) {
        let Some(LspServerSlot::Ready { client, .. }) = self.lsp_servers.get(key) else {
            return;
        };
        let client = Arc::clone(client);
        let scope = key.0;
        for i in 0..self.tabs.len() {
            let Some((tab_key, uri, _)) = self.tab_lsp_binding(&self.tabs[i]) else {
                continue;
            };
            if tab_key != *key || !self.tabs[i].lsp_opened {
                continue;
            }
            let version = self.tabs[i].lsp_version;
            let line_count = self.tabs[i]
                .editor
                .document()
                .map(|d| d.line_count() as u32)
                .unwrap_or(0);
            let window = compute_lsp_viewport_window(&self.tabs[i], line_count);
            match kind {
                LspRefreshKind::SemanticTokens => {
                    self.tabs[i].lsp_semantic_result_id = None;
                    spawn_lsp_semantic_tokens(
                        &self.rt,
                        Arc::clone(&client),
                        scope,
                        uri,
                        version,
                        line_count > LARGE_FILE_VIEWPORT_LINES,
                        window,
                        None,
                        self.event_tx.clone(),
                        self.notifier.clone(),
                    );
                }
                LspRefreshKind::InlayHints => {
                    if line_count > 0 {
                        spawn_lsp_inlay_hints(
                            &self.rt,
                            Arc::clone(&client),
                            scope,
                            uri,
                            version,
                            window,
                            self.event_tx.clone(),
                            self.notifier.clone(),
                        );
                    }
                }
                LspRefreshKind::CodeLens => {
                    spawn_lsp_code_lenses(
                        &self.rt,
                        Arc::clone(&client),
                        scope,
                        uri,
                        version,
                        self.event_tx.clone(),
                        self.notifier.clone(),
                    );
                }
                LspRefreshKind::Diagnostics => {
                    if client.supports_pull_diagnostics() {
                        spawn_lsp_pull_diagnostics(
                            &self.rt,
                            Arc::clone(&client),
                            scope,
                            uri,
                            None,
                            self.event_tx.clone(),
                            self.notifier.clone(),
                        );
                    }
                }
            }
        }
    }

    pub fn poll_viewport_lsp_enhancements(&mut self, tab_idx: usize) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        if !tab.lsp_opened || tab.lsp_dirty_sync {
            return;
        }
        let line_count = tab
            .editor
            .document()
            .map(|d| d.line_count() as u32)
            .unwrap_or(0);
        if line_count <= LARGE_FILE_VIEWPORT_LINES {
            return;
        }
        let Some((vis_start, vis_end)) = tab.editor.visible_line_range() else {
            return;
        };
        let covered = tab
            .lsp_viewport_enhancements_range
            .is_some_and(|(s, e)| vis_start >= s && vis_end <= e);
        if covered {
            return;
        }
        let Some((key, uri, client)) = self.ready_lsp_client(tab) else {
            return;
        };
        let window = compute_lsp_viewport_window(tab, line_count);
        let version = tab.lsp_version;
        self.tabs[tab_idx].lsp_viewport_enhancements_range = Some(window);

        if client.supports_inlay_hint() {
            spawn_lsp_inlay_hints(
                &self.rt,
                Arc::clone(&client),
                key.0,
                uri.clone(),
                version,
                window,
                self.event_tx.clone(),
                self.notifier.clone(),
            );
        }
        if client.supports_semantic_tokens_range() {
            spawn_lsp_semantic_tokens(
                &self.rt,
                client,
                key.0,
                uri,
                version,
                true,
                window,
                None,
                self.event_tx.clone(),
                self.notifier.clone(),
            );
        }
    }

    pub fn expand_selection_for_tab(&mut self, tab_idx: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let cur_sel = tab.editor.selection_range().map(|r| LspRange {
            start: LspPosition {
                line: r.start.line.max(0) as u32,
                character: r.start.column.max(0) as u32,
            },
            end: LspPosition {
                line: r.end.line.max(0) as u32,
                character: r.end.column.max(0) as u32,
            },
        });
        if let Some(sel) = cur_sel
            && tab.selection_range_chain.get(tab.selection_range_idx) == Some(&sel)
            && tab.selection_range_idx + 1 < tab.selection_range_chain.len()
        {
            let next_idx = tab.selection_range_idx + 1;
            let next_range = tab.selection_range_chain[next_idx];
            self.tabs[tab_idx].selection_range_idx = next_idx;
            let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
            let _ = self.tabs[tab_idx].editor.set_selection(
                next_range.start.line as usize,
                next_range.start.character as usize,
                next_range.end.line as usize,
                next_range.end.character as usize,
                &mut measurer,
            );
            self.tabs[tab_idx].ensure_cursor_comfort = true;
            self.tabs[tab_idx].render_model = None;
            return;
        }

        let tab_path = tab.path.clone();
        let pos = tab.editor.cursor_position();
        let line = pos.line.max(0) as usize;
        let col = pos.column.max(0) as usize;
        let Some((_, uri, client)) = self.ready_lsp_client(tab) else {
            return;
        };
        if !client.supports_selection_range() {
            return;
        }
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(ranges) = client
                .selection_ranges(&uri, line as u32, col as u32)
                .await
                && !ranges.is_empty()
            {
                let _ = tx.send(AppEvent::LspSelectionRangesResult {
                    tab_path,
                    line,
                    col,
                    ranges,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn shrink_selection_for_tab(&mut self, tab_idx: usize) {
        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return;
        };
        let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
        if tab.selection_range_idx > 0
            && let Some(prev) = tab.selection_range_chain.get(tab.selection_range_idx - 1).copied()
        {
            tab.selection_range_idx -= 1;
            let _ = tab.editor.set_selection(
                prev.start.line as usize,
                prev.start.character as usize,
                prev.end.line as usize,
                prev.end.character as usize,
                &mut measurer,
            );
            tab.ensure_cursor_comfort = true;
            tab.render_model = None;
        } else if let Some(sel) = tab.editor.selection_range() {
            tab.selection_range_chain.clear();
            tab.selection_range_idx = 0;
            let _ = tab.editor.goto_position(
                sel.start.line.max(0) as usize,
                sel.start.column.max(0) as usize,
                &mut measurer,
            );
            tab.render_model = None;
        }
    }

    pub fn request_lsp_call_hierarchy(&mut self, tab_idx: usize, line: usize, col: usize) {
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let Some((key, uri, client)) = self.ready_lsp_client(tab) else {
            self.show_toast("LSP not ready for Call Hierarchy", false);
            return;
        };
        if !client.supports_call_hierarchy() {
            self.show_toast(
                format!("{} does not advertise call hierarchy", client.server_name()),
                false,
            );
            return;
        }
        let scope = key.0;
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            match client
                .prepare_call_hierarchy(&uri, line as u32, col as u32)
                .await
            {
                Ok(items) => {
                    if let Some(root) = items.into_iter().next() {
                        let calls = client.incoming_calls(&root).await.unwrap_or_default();
                        let _ = tx.send(AppEvent::LspCallHierarchyReady {
                            scope,
                            root,
                            direction: CallHierarchyDirection::Incoming,
                            calls,
                        });
                    } else {
                        let _ = tx.send(AppEvent::RemoteWorkspaceEditDone {
                            message: "No call hierarchy symbol at cursor".to_string(),
                        });
                    }
                    ctx.request_repaint();
                }
                Err(err) => {
                    tracing::debug!("LSP prepareCallHierarchy error: {err:#}");
                }
            }
        });
    }

    pub fn query_call_hierarchy_calls(
        &mut self,
        scope: LspScope,
        root: LspCallHierarchyItem,
        direction: CallHierarchyDirection,
    ) {
        let is_remote = scope == LspScope::Remote;
        let target_path = uri_to_path(&root.uri, is_remote);
        let preferred_plugin = self
            .plugins
            .resolve_lsp_for_path(&target_path)
            .map(|p| p.plugin_id);
        let client_opt = preferred_plugin
            .and_then(|pid| self.lsp_servers.get(&(scope, pid)))
            .and_then(|slot| match slot {
                LspServerSlot::Ready { client, .. } if client.supports_call_hierarchy() => {
                    Some(Arc::clone(client))
                }
                _ => None,
            })
            .or_else(|| {
                self.lsp_servers.iter().find_map(|((s, _), slot)| {
                    if *s == scope
                        && let LspServerSlot::Ready { client, .. } = slot
                        && client.supports_call_hierarchy()
                    {
                        Some(Arc::clone(client))
                    } else {
                        None
                    }
                })
            });
        let Some(client) = client_opt else {
            return;
        };
        self.call_hierarchy.root = Some(root.clone());
        self.call_hierarchy.direction = direction;
        self.call_hierarchy.loading = true;
        self.call_hierarchy.calls.clear();
        self.call_hierarchy.selected = 0;

        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            let calls = match direction {
                CallHierarchyDirection::Incoming => {
                    client.incoming_calls(&root).await.unwrap_or_default()
                }
                CallHierarchyDirection::Outgoing => {
                    client.outgoing_calls(&root).await.unwrap_or_default()
                }
            };
            let _ = tx.send(AppEvent::LspCallHierarchyReady {
                scope,
                root,
                direction,
                calls,
            });
            ctx.request_repaint();
        });
    }

    pub fn maybe_request_on_type_format(
        &mut self,
        tab_idx: usize,
        line: usize,
        col: usize,
        ch: String,
    ) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let Some((_, uri, client)) = self.ready_lsp_client(tab) else {
            return;
        };
        if !client.on_type_formatting_triggers().iter().any(|t| t == &ch) {
            return;
        }
        self.flush_tab_lsp_sync(tab_idx);
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let tab_path = tab.path.clone();
        let version = tab.lsp_version;
        let tab_size = self.config.editor.tab_size;
        let insert_spaces = self.config.editor.insert_spaces;
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(edits) = client
                .format_on_type(&uri, line as u32, col as u32, &ch, tab_size, insert_spaces)
                .await
                && !edits.is_empty()
            {
                let _ = tx.send(AppEvent::LspOnTypeFormatResult {
                    tab_path,
                    version,
                    edits,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn poll_document_highlights(&mut self, tab_idx: usize) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        let pos = tab.editor.cursor_position();
        let cur = (pos.line.max(0) as usize, pos.column.max(0) as usize);
        if self.signature_help.open
            && (self.signature_help.tab_path != tab.path || self.signature_help.line != cur.0)
        {
            self.signature_help.open = false;
        }

        let Some((key, uri, client)) = self.ready_lsp_client(tab) else {
            return;
        };
        if !client.supports_document_highlight() {
            return;
        }

        let tab = &mut self.tabs[tab_idx];
        if tab.last_highlight_cursor != Some(cur) {
            tab.last_highlight_cursor = Some(cur);
            tab.highlight_pending_since = Some(Instant::now());
            self.notifier
                .request_repaint_after(Duration::from_millis(190));
            return;
        }
        let Some(since) = tab.highlight_pending_since else {
            return;
        };
        const HIGHLIGHT_DEBOUNCE_MS: u64 = 180;
        let elapsed = since.elapsed().as_millis() as u64;
        if elapsed < HIGHLIGHT_DEBOUNCE_MS {
            self.notifier.request_repaint_after(Duration::from_millis(
                HIGHLIGHT_DEBOUNCE_MS.saturating_sub(elapsed).max(16),
            ));
            return;
        }
        tab.highlight_pending_since = None;
        if tab.editor.selection_range().is_some() {
            let _ = tab.editor.clear_document_highlights();
            tab.render_model = None;
            return;
        }
        let scope = key.0;
        let tx = self.event_tx.clone();
        let ctx = self.notifier.clone();
        self.rt.spawn(async move {
            if let Ok(highlights) = client
                .document_highlights(&uri, cur.0 as u32, cur.1 as u32)
                .await
            {
                let _ = tx.send(AppEvent::LspDocumentHighlights {
                    scope,
                    uri,
                    line: cur.0,
                    col: cur.1,
                    highlights,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn apply_text_edits(&mut self, tab_idx: usize, edits: &[LspTextEdit]) {
        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return;
        };
        let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
        for edit in edits {
            match tab.editor.replace_text(
                edit.range.start.line as usize,
                edit.range.start.character as usize,
                edit.range.end.line as usize,
                edit.range.end.character as usize,
                &edit.new_text,
                &mut measurer,
            ) {
                Ok(res) if !res.text_changes.is_empty() => {
                    tab.pending_lsp_changes.extend(res.text_changes);
                }
                _ => {
                    tab.lsp_force_full_sync = true;
                }
            }
        }
        tab.dirty = true;
        tab.needs_highlight = true;
        tab.last_edit_at = Some(Instant::now());
        tab.lsp_dirty_sync = true;
        tab.last_lsp_edit_at = Some(Instant::now());
        tab.ensure_cursor_comfort = true;
        tab.render_model = None;
        if tab.sweetline_session.is_some()
            && let Some(full) = tab.editor.document().map(|d| d.text_utf8())
            && let Some(session) = tab.sweetline_session.as_mut()
        {
            let _ = session.reset_full_text(&full);
            tab.sweetline_viewport_dirty = true;
        }
    }

    pub fn jump_to_location(&mut self, path: String, is_remote: bool, line: usize, column: usize) {
        if let Some(existing) = self
            .tabs
            .iter()
            .position(|t| t.source.is_remote() == is_remote && paths_equivalent(&t.path, &path, is_remote))
        {
            self.active_tab = Some(existing);
            let mut measurer = self.measurer_factory.create(self.config.editor.font_size);
            let _ = self.tabs[existing]
                .editor
                .goto_position(line, column, &mut measurer);
            self.tabs[existing].ensure_cursor_comfort = true;
            self.tabs[existing].render_model = None;
            self.pending_editor_focus = true;
            return;
        }

        self.pending_goto = Some(PendingGoto {
            path: path.clone(),
            is_remote,
            line,
            column,
        });
        if is_remote {
            self.request_open_remote_file(RemoteEntry {
                name: remote_file_name(&path).to_string(),
                path,
                kind: EntryKind::File,
                size: 0,
                modified_epoch_secs: None,
                permissions: None,
            });
        } else {
            self.open_local_file(PathBuf::from(path));
        }
    }

    pub fn diagnostic_counts(&self) -> (usize, usize) {
        let mut errors = 0usize;
        let mut warnings = 0usize;
        for list in self.workspace_diagnostics.values() {
            for d in list {
                match d.severity {
                    LspSeverity::Error => errors += 1,
                    LspSeverity::Warning => warnings += 1,
                    _ => {}
                }
            }
        }
        (errors, warnings)
    }

    pub fn collect_plugin_runtime_status(&self) -> HashMap<String, PluginRuntimeStatus> {
        let mut out: HashMap<String, PluginRuntimeStatus> = HashMap::new();
        for ((scope, plugin_id), slot) in &self.lsp_servers {
            let scope_label = match scope {
                LspScope::Remote => "Remote",
                LspScope::Local => "Local",
            };
            let status = match slot {
                LspServerSlot::Ready {
                    client,
                    server_name,
                    ..
                } => PluginRuntimeStatus::Running {
                    scope: scope_label,
                    server_name: server_name.clone(),
                    semantic_tokens: client.supports_semantic_tokens(),
                    folding: client.supports_folding_range(),
                    formatting: client.supports_formatting(),
                },
                LspServerSlot::Starting { .. } => {
                    PluginRuntimeStatus::Starting { scope: scope_label }
                }
                LspServerSlot::Failed(err) => PluginRuntimeStatus::Failed {
                    scope: scope_label,
                    error: err.clone(),
                },
            };
            // Prefer Remote or Running status if both local & remote instances exist
            let replace = match out.get(plugin_id) {
                None => true,
                Some(PluginRuntimeStatus::Running { .. }) => *scope == LspScope::Remote,
                _ => true,
            };
            if replace {
                out.insert(plugin_id.clone(), status);
            }
        }
        out
    }

    pub fn collect_problem_entries(&self) -> Vec<ProblemEntry> {
        let mut out = Vec::new();
        for ((scope, path), diags) in &self.workspace_diagnostics {
            for d in diags {
                out.push(ProblemEntry {
                    path: path.clone(),
                    is_remote: *scope == LspScope::Remote,
                    diagnostic: d.clone(),
                });
            }
        }
        out.sort_by(|a, b| {
            a.diagnostic
                .severity
                .cmp(&b.diagnostic.severity)
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.diagnostic.range.start.cmp(&b.diagnostic.range.start))
        });
        out
    }

    pub fn handle_file_tree_action(&mut self, action: FileTreeAction) {
        match action {
            FileTreeAction::SwitchMode(mode) => {
                self.explorer_mode = mode;
            }
            FileTreeAction::OpenLocalFolderDialog => {
                self.spawn_file_dialog(DialogKind::OpenFolder);
            }
            FileTreeAction::AddWorkspaceFolderDialog => {
                self.spawn_file_dialog(DialogKind::AddWorkspaceFolder);
            }
            FileTreeAction::SelectWorkspaceFolder(dir) => {
                self.select_local_workspace_folder(dir);
            }
            FileTreeAction::RemoveWorkspaceFolder(dir) => {
                self.remove_local_workspace_folder(dir);
            }
            FileTreeAction::OpenLocalFileDialog => {
                self.spawn_file_dialog(DialogKind::OpenFile);
            }
            FileTreeAction::NewUntitledFile => {
                self.create_untitled_tab();
            }
            FileTreeAction::OpenConnectModal => {
                self.connect_modal.open = true;
            }
            FileTreeAction::ChangeRoot(new_root) => match self.explorer_mode {
                ExplorerMode::Local => self.open_local_folder(PathBuf::from(new_root)),
                ExplorerMode::Remote => self.set_remote_workspace_root(new_root),
            },
            FileTreeAction::RefreshDir(dir) | FileTreeAction::ExpandDir(dir) => {
                match self.explorer_mode {
                    ExplorerMode::Local => self.refresh_local_dir(&dir),
                    ExplorerMode::Remote => self.request_list_remote_dir(dir),
                }
            }
            FileTreeAction::OpenFile(entry) => match self.explorer_mode {
                ExplorerMode::Local => self.open_local_file(PathBuf::from(&entry.path)),
                ExplorerMode::Remote => self.request_open_remote_file(entry),
            },
            FileTreeAction::OpenTerminalInDir(dir) => {
                self.spawn_terminal(Some(dir), None);
            }
            FileTreeAction::CreateFile { parent_dir, path } => match self.explorer_mode {
                ExplorerMode::Local => {
                    let p = PathBuf::from(&path);
                    match local_fs::create_local_file(&p) {
                        Ok(()) => {
                            self.notify_lsp_watched_files(
                                LspScope::Local,
                                &[(path_to_uri(&path, false), LspFileChangeType::Created)],
                            );
                            self.refresh_local_dir(&parent_dir);
                            self.open_local_file(p);
                            self.show_toast(format!("Created {path}"), false);
                        }
                        Err(err) => self.show_toast(format!("{err:#}"), true),
                    }
                }
                ExplorerMode::Remote => {
                    let Some(backend) = self.backend.clone() else {
                        return;
                    };
                    let tx = self.event_tx.clone();
                    let ctx = self.notifier.clone();
                    self.rt.spawn(async move {
                        match backend.create_file(&path).await {
                            Ok(()) => {
                                let uri = path_to_uri(&path, true);
                                let _ = tx.send(AppEvent::FsMutationDone {
                                    parent_dir,
                                    message: format!("Created file {path}"),
                                    watched_changes: vec![(uri, LspFileChangeType::Created)],
                                });
                                let _ = tx.send(AppEvent::FileLoaded {
                                    path,
                                    content: String::new(),
                                });
                            }
                            Err(err) => {
                                let _ = tx.send(AppEvent::FsMutationFailed(format!("{err:#}")));
                            }
                        }
                        ctx.request_repaint();
                    });
                }
            },
            FileTreeAction::CreateDir { parent_dir, path } => match self.explorer_mode {
                ExplorerMode::Local => match local_fs::create_local_dir(Path::new(&path)) {
                    Ok(()) => {
                        self.notify_lsp_watched_files(
                            LspScope::Local,
                            &[(path_to_uri(&path, false), LspFileChangeType::Created)],
                        );
                        self.refresh_local_dir(&parent_dir);
                        self.show_toast(format!("Created folder {path}"), false);
                    }
                    Err(err) => self.show_toast(format!("{err:#}"), true),
                },
                ExplorerMode::Remote => {
                    let Some(backend) = self.backend.clone() else {
                        return;
                    };
                    let tx = self.event_tx.clone();
                    let ctx = self.notifier.clone();
                    self.rt.spawn(async move {
                        match backend.create_dir(&path).await {
                            Ok(()) => {
                                let uri = path_to_uri(&path, true);
                                let _ = tx.send(AppEvent::FsMutationDone {
                                    parent_dir,
                                    message: format!("Created directory {path}"),
                                    watched_changes: vec![(uri, LspFileChangeType::Created)],
                                });
                            }
                            Err(err) => {
                                let _ = tx.send(AppEvent::FsMutationFailed(format!("{err:#}")));
                            }
                        }
                        ctx.request_repaint();
                    });
                }
            },
            FileTreeAction::Rename { old_path, new_path } => match self.explorer_mode {
                ExplorerMode::Local => {
                    let parent_dir = local_fs::parent_local_path(&old_path);
                    match local_fs::rename_local(Path::new(&old_path), Path::new(&new_path)) {
                        Ok(()) => {
                            let new_pb = PathBuf::from(&new_path);
                            let resolved = self.plugins.resolve_language_for_path(&new_path);
                            let renamed_idx = self.tabs.iter().position(|t| t.path == old_path);
                            if let Some(idx) = renamed_idx {
                                self.notify_lsp_closed(idx);
                                let tab = &mut self.tabs[idx];
                                tab.source = TabSource::Local(new_pb.clone());
                                tab.path = new_path.clone();
                                tab.title = local_fs::local_file_name(&new_pb);
                                tab.language_id = resolved.as_ref().map(|l| l.id.clone());
                                tab.language_name = resolved
                                    .as_ref()
                                    .map(|l| l.display_name.clone())
                                    .unwrap_or_else(|| "Plain Text".to_string());
                                tab.lsp_uri = Some(path_to_uri(&new_path, false));
                                tab.lsp_opened = false;
                                tab.lsp_diagnostic_result_id = None;
                                tab.pending_lsp_changes.clear();
                                tab.lsp_force_full_sync = false;
                                apply_language_config_to_editor(&mut tab.editor, resolved.as_ref());
                                self.resolve_tab_highlighter(idx);
                                self.ensure_lsp_for_tab(idx);
                            }
                            self.notify_lsp_watched_files(
                                LspScope::Local,
                                &[
                                    (path_to_uri(&old_path, false), LspFileChangeType::Deleted),
                                    (path_to_uri(&new_path, false), LspFileChangeType::Created),
                                ],
                            );
                            self.refresh_local_dir(&parent_dir);
                            self.show_toast(format!("Renamed to {new_path}"), false);
                        }
                        Err(err) => self.show_toast(format!("{err:#}"), true),
                    }
                }
                ExplorerMode::Remote => {
                    let Some(backend) = self.backend.clone() else {
                        return;
                    };
                    let parent_dir = parent_remote_path(&old_path);
                    let resolved = self.plugins.resolve_language_for_path(&new_path);
                    let renamed_idx = self.tabs.iter().position(|t| t.path == old_path);
                    if let Some(idx) = renamed_idx {
                        self.notify_lsp_closed(idx);
                        let tab = &mut self.tabs[idx];
                        tab.source = TabSource::Remote(new_path.clone());
                        tab.path = new_path.clone();
                        tab.title = remote_file_name(&new_path).to_string();
                        tab.language_id = resolved.as_ref().map(|l| l.id.clone());
                        tab.language_name = resolved
                            .as_ref()
                            .map(|l| l.display_name.clone())
                            .unwrap_or_else(|| "Plain Text".to_string());
                        tab.lsp_uri = Some(path_to_uri(&new_path, true));
                        tab.lsp_opened = false;
                        tab.lsp_diagnostic_result_id = None;
                        tab.pending_lsp_changes.clear();
                        tab.lsp_force_full_sync = false;
                        apply_language_config_to_editor(&mut tab.editor, resolved.as_ref());
                        self.resolve_tab_highlighter(idx);
                        self.ensure_lsp_for_tab(idx);
                    }
                    let tx = self.event_tx.clone();
                    let ctx = self.notifier.clone();
                    self.rt.spawn(async move {
                        match backend.rename(&old_path, &new_path).await {
                            Ok(()) => {
                                let old_uri = path_to_uri(&old_path, true);
                                let new_uri = path_to_uri(&new_path, true);
                                let _ = tx.send(AppEvent::FsMutationDone {
                                    parent_dir,
                                    message: format!("Renamed to {new_path}"),
                                    watched_changes: vec![
                                        (old_uri, LspFileChangeType::Deleted),
                                        (new_uri, LspFileChangeType::Created),
                                    ],
                                });
                            }
                            Err(err) => {
                                let _ = tx.send(AppEvent::FsMutationFailed(format!("{err:#}")));
                            }
                        }
                        ctx.request_repaint();
                    });
                }
            },
            FileTreeAction::Delete(entry) => match self.explorer_mode {
                ExplorerMode::Local => {
                    let parent_dir = local_fs::parent_local_path(&entry.path);
                    let is_dir = entry.kind == EntryKind::Directory;
                    match local_fs::remove_local_entry(Path::new(&entry.path), is_dir) {
                        Ok(()) => {
                            self.notify_lsp_watched_files(
                                LspScope::Local,
                                &[(path_to_uri(&entry.path, false), LspFileChangeType::Deleted)],
                            );
                            self.refresh_local_dir(&parent_dir);
                            self.show_toast(format!("Deleted {}", entry.path), false);
                        }
                        Err(err) => self.show_toast(format!("{err:#}"), true),
                    }
                }
                ExplorerMode::Remote => {
                    let Some(backend) = self.backend.clone() else {
                        return;
                    };
                    let parent_dir = parent_remote_path(&entry.path);
                    let tx = self.event_tx.clone();
                    let ctx = self.notifier.clone();
                    self.rt.spawn(async move {
                        let res = if entry.kind == EntryKind::Directory {
                            backend.remove_dir(&entry.path).await
                        } else {
                            backend.remove_file(&entry.path).await
                        };
                        match res {
                            Ok(()) => {
                                let uri = path_to_uri(&entry.path, true);
                                let _ = tx.send(AppEvent::FsMutationDone {
                                    parent_dir,
                                    message: format!("Deleted {}", entry.path),
                                    watched_changes: vec![(uri, LspFileChangeType::Deleted)],
                                });
                            }
                            Err(err) => {
                                let _ = tx.send(AppEvent::FsMutationFailed(format!("{err:#}")));
                            }
                        }
                        ctx.request_repaint();
                    });
                }
            },
        }
    }

}

async fn resolve_remote_workspace_root(
    backend: &Arc<dyn RemoteBackend>,
    file_path: &str,
    markers: &[String],
) -> Option<String> {
    if markers.is_empty() {
        return None;
    }
    let mut ancestors = Vec::new();
    let mut cur = parent_remote_path(file_path);
    for _ in 0..24 {
        if cur.is_empty() {
            break;
        }
        ancestors.push(cur.clone());
        let parent = parent_remote_path(&cur);
        if parent == cur {
            break;
        }
        cur = parent;
    }
    for raw_marker in markers {
        let marker = raw_marker.trim();
        if marker.is_empty() {
            continue;
        }
        for dir in &ancestors {
            let candidate = join_remote_path(dir, marker);
            if backend.stat(&candidate).await.is_ok() {
                return Some(dir.clone());
            }
        }
    }
    None
}

fn populate_detail_from_installed(
    st: &mut ExtensionDetailState,
    installed: Option<&yare_plugin::InstalledPlugin>,
) {
    let Some(plugin) = installed else {
        return;
    };
    if let Some(readme_path) = &plugin.manifest.readme_path
        && let Ok(raw) = std::fs::read_to_string(readme_path)
    {
        st.local_readme = Some(if raw.len() > 512 * 1024 {
            raw.chars().take(128 * 1024).collect()
        } else {
            raw
        });
    }
    if let Some(lsp) = &plugin.manifest.lsp {
        st.lsp_command = lsp.command.clone();
        st.lsp_args = lsp.args.join(" ");
        let langs = if !lsp.languages.is_empty() {
            lsp.languages.clone()
        } else if !plugin.manifest.languages.is_empty() {
            plugin
                .manifest
                .languages
                .iter()
                .map(|l| l.id.clone())
                .collect()
        } else {
            plugin.manifest.activation_languages.clone()
        };
        st.lsp_languages = langs.join(", ");
        st.lsp_triggers = lsp.trigger_characters.join(" ");
        st.lsp_binary_source = lsp.binary_source;
        st.lsp_target_version = lsp.target_version.clone().unwrap_or_default();
        st.lsp_auto_check_updates = lsp.auto_check_updates;
        st.lsp_install_cmd = lsp
            .install
            .iter()
            .find_map(|m| match m {
                LspInstallMethod::Command { label, command, .. }
                    if label.as_deref() == Some("Custom override") =>
                {
                    Some(command.clone())
                }
                _ => None,
            })
            .unwrap_or_default();
    } else {
        st.lsp_command.clear();
        st.lsp_args.clear();
        let default_langs: Vec<String> = if !plugin.manifest.languages.is_empty() {
            plugin
                .manifest
                .languages
                .iter()
                .map(|l| l.id.clone())
                .collect()
        } else {
            plugin.manifest.activation_languages.clone()
        };
        st.lsp_languages = default_langs.join(", ");
        st.lsp_triggers = ".".to_string();
        st.lsp_install_cmd.clear();
        st.lsp_binary_source = LspBinarySource::Auto;
        st.lsp_target_version.clear();
        st.lsp_auto_check_updates = true;
    }
}

async fn run_local_shell_command(command: &str) -> anyhow::Result<(bool, String, String)> {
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

    let output = cmd.output().await?;
    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

pub fn open_directory_in_os(dir: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(dir).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

pub fn paths_equivalent(a: &str, b: &str, is_remote: bool) -> bool {
    if a == b {
        return true;
    }
    if !is_remote && cfg!(windows) {
        return a.replace('\\', "/").eq_ignore_ascii_case(&b.replace('\\', "/"));
    }
    false
}

fn apply_diagnostics_to_tab(tab: &mut EditorTab) {
    let _ = tab.editor.clear_diagnostics();
    if tab.diagnostics.is_empty() {
        tab.render_model = None;
        return;
    }
    let mut by_line: std::collections::BTreeMap<u32, Vec<DiagnosticSpan>> =
        std::collections::BTreeMap::new();
    for d in &tab.diagnostics {
        let line = d.range.start.line;
        let col = d.range.start.character;
        let len = if d.range.end.line == line && d.range.end.character > col {
            d.range.end.character - col
        } else {
            1
        };
        let severity = match d.severity {
            LspSeverity::Error => DiagnosticSeverity::Error,
            LspSeverity::Warning => DiagnosticSeverity::Warning,
            LspSeverity::Information => DiagnosticSeverity::Info,
            LspSeverity::Hint => DiagnosticSeverity::Hint,
        };
        by_line.entry(line).or_default().push(DiagnosticSpan {
            column: col,
            length: len.max(1),
            severity,
        });
    }
    let batch: Vec<(u32, Vec<DiagnosticSpan>)> = by_line.into_iter().collect();
    let _ = tab.editor.set_batch_line_diagnostics(&batch);
    tab.render_model = None;
}

/// Resolves the active syntax grammar from all matching enabled plugins for a file.
///
/// - If the user explicitly saved a choice (`__none__` or a still-valid grammar ID), honor it.
/// - If exactly 1 plugin matches, use it automatically.
/// - If 2+ plugins match (whether SweetLine vs TextMate OR two VS Code TextMate plugins!)
///   and no valid user preference exists, return `(None, true)` so the user chooses explicitly.
pub fn resolve_grammar_selection(
    candidates: &[GrammarChoice],
    preferred: Option<&str>,
) -> (Option<GrammarChoice>, bool) {
    if candidates.is_empty() {
        return (None, false);
    }
    if let Some(pref) = preferred {
        if pref == "__none__" {
            return (None, false);
        }
        if let Some(found) = candidates.iter().find(|c| c.id == pref) {
            return (Some(found.clone()), false);
        }
    }
    if candidates.len() == 1 {
        return (Some(candidates[0].clone()), false);
    }
    (None, true)
}

pub fn apply_language_config_to_editor(
    editor: &mut Editor,
    resolved: Option<&yare_plugin::ResolvedLanguage>,
) {
    if let Some(cfg) = resolved.and_then(|r| r.configuration.as_ref()) {
        if !cfg.brackets.is_empty() {
            let _ = editor.set_bracket_pairs(&cfg.brackets);
        }
        if !cfg.auto_closing_pairs.is_empty() {
            let _ = editor.set_auto_closing_pairs(&cfg.auto_closing_pairs);
        }
    }
}

/// Strips VS Code snippet placeholder syntax (`$0`, `$1`, `${1:default}`, `${1|a,b|}`) into clean
/// insertable code text so imported `.vsix` snippets work cleanly inside SweetEditor.
pub fn strip_vscode_snippet_placeholders(body: &str) -> String {
    let bytes = body.as_bytes();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && matches!(bytes[i + 1], b'$' | b'}' | b'\\') {
            out.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }
        if bytes[i] == b'$' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                // Find matching '}'
                let start = i + 2;
                let mut depth = 1usize;
                let mut j = start;
                while j < bytes.len() && depth > 0 {
                    if bytes[j] == b'\\' && j + 1 < bytes.len() {
                        j += 2;
                        continue;
                    }
                    if bytes[j] == b'{' {
                        depth += 1;
                    } else if bytes[j] == b'}' {
                        depth -= 1;
                    }
                    if depth > 0 {
                        j += 1;
                    }
                }
                if depth == 0 {
                    let inner = &body[start..j];
                    if let Some((_, default_val)) = inner.split_once(':') {
                        out.push_str(&strip_vscode_snippet_placeholders(default_val));
                    } else if let Some((_, choices)) = inner.split_once('|') {
                        let first = choices
                            .trim_end_matches('|')
                            .split(',')
                            .next()
                            .unwrap_or("");
                        out.push_str(first);
                    }
                    i = j + 1;
                    continue;
                }
            } else if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
                i += 2;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                continue;
            }
        }
        if let Some(ch) = body[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

pub fn to_language_folding_context(cfg: &LanguageConfiguration) -> LanguageFoldingContext {
    LanguageFoldingContext {
        line_comment: cfg.line_comment.clone(),
        block_comment: cfg.block_comment.clone(),
        single_quote_strings: cfg.auto_closing_pairs.contains(&('\'', '\'')),
        backtick_strings: cfg.auto_closing_pairs.contains(&('`', '`')),
        off_side: cfg.folding.as_ref().is_some_and(|f| f.off_side),
        start_marker: cfg.folding.as_ref().and_then(|f| f.start_marker.clone()),
        end_marker: cfg.folding.as_ref().and_then(|f| f.end_marker.clone()),
    }
}

pub fn to_folding_rule_specs(rules: &[FoldRule]) -> Vec<FoldingRuleSpec> {
    rules
        .iter()
        .map(|r| FoldingRuleSpec {
            kind: r.kind.clone(),
            start: r.start.clone(),
            end: r.end.clone(),
            nested: r.nested,
            include_end: r.include_end,
            opaque: r.opaque,
            fence: r.fence.clone(),
            group: r.group.clone(),
            min_lines: r.min_lines,
            section: r.section.clone(),
            delimiters: r.delimiters.clone(),
            prefix: r.prefix.clone(),
            replace_line: r.replace_line,
            collapsed_text: r.collapsed_text.clone(),
        })
        .collect()
}

pub fn resolve_lsp_fold_regions(
    ranges: &[LspFoldingRange],
    doc: Option<&Document>,
    rules: &[FoldRule],
) -> Vec<FoldRegion> {
    let line_count = doc.map(Document::line_count).unwrap_or(0);
    ranges
        .iter()
        .map(|r| {
            let mut region = FoldRegion::new(r.start_line, r.end_line).with_tail_hidden();
            region.collapsed_text = r.collapsed_text.clone();
            if let Some(sc) = r.start_character
                && (sc > 0 || region.collapsed_text.is_some())
            {
                region.start_column = Some(sc);
            }
            if let Some(ec) = r.end_character {
                region.end_column = Some(ec);
            }

            if !rules.is_empty()
                && (region.start_column.is_none() || region.collapsed_text.is_none())
                && (r.start_line as usize) < line_count
                && let Some(doc_ref) = doc
            {
                let start_line_text = doc_ref.line_utf8(r.start_line as usize);
                for rule in rules {
                    if let Some((rule_col, rule_text)) =
                        rule.match_line(r.kind.as_deref(), &start_line_text)
                    {
                        if region.start_column.is_none() {
                            region.start_column = rule_col;
                        }
                        if region.collapsed_text.is_none() {
                            region.collapsed_text = rule_text;
                        }
                        break;
                    }
                }
            }
            region
        })
        .collect()
}

fn send_tab_lsp_changes(client: &LspClient, uri: &str, tab: &mut EditorTab) -> bool {
    let changes = std::mem::take(&mut tab.pending_lsp_changes);
    let force_full = std::mem::take(&mut tab.lsp_force_full_sync);
    tab.lsp_dirty_sync = false;

    if client.sync_kind() == LspTextDocumentSyncKind::None {
        return false;
    }

    tab.lsp_version += 1;
    if client.supports_incremental_sync()
        && !force_full
        && !changes.is_empty()
        && changes.len() <= 512
    {
        let lsp_changes: Vec<LspContentChange> = changes
            .into_iter()
            .map(|c| {
                LspContentChange::incremental(
                    LspRange {
                        start: LspPosition {
                            line: c.range.start.line.max(0) as u32,
                            character: c.range.start.column.max(0) as u32,
                        },
                        end: LspPosition {
                            line: c.range.end.line.max(0) as u32,
                            character: c.range.end.column.max(0) as u32,
                        },
                    },
                    c.new_text,
                )
            })
            .collect();
        return client
            .did_change_incremental(uri, tab.lsp_version, &lsp_changes)
            .is_ok();
    }

    if let Some(doc) = tab.editor.document() {
        let text = doc.text_utf8();
        return client.did_change(uri, tab.lsp_version, &text).is_ok();
    }
    false
}

fn format_diagnostic_with_related(d: &LspDiagnostic, is_remote: bool) -> String {
    if d.related.is_empty() {
        return d.message.clone();
    }
    let mut out = d.message.clone();
    for rel in d.related.iter().take(4) {
        let path = uri_to_path(&rel.location.uri, is_remote);
        let file = path.rsplit(['/', '\\']).next().unwrap_or(&path);
        out.push_str(&format!(
            "\n  ↳ {file}:{} — {}",
            rel.location.range.start.line + 1,
            rel.message.lines().next().unwrap_or(&rel.message)
        ));
    }
    out
}

fn spawn_lsp_pull_diagnostics(
    rt: &Runtime,
    client: Arc<LspClient>,
    scope: LspScope,
    uri: String,
    previous_result_id: Option<String>,
    tx: mpsc::UnboundedSender<AppEvent>,
    ctx: Arc<dyn RepaintNotifier>,
) {
    rt.spawn(async move {
        if let Ok(Some(report)) = client
            .document_diagnostic(&uri, previous_result_id.as_deref())
            .await
        {
            let (result_id, diagnostics) = match report {
                LspDocumentDiagnosticReport::Full { result_id, items } => (result_id, Some(items)),
                LspDocumentDiagnosticReport::Unchanged { result_id } => {
                    (result_id.or(previous_result_id), None)
                }
            };
            let _ = tx.send(AppEvent::LspPullDiagnostics {
                scope,
                uri,
                result_id,
                diagnostics,
            });
            ctx.request_repaint();
        }
    });
}

const LARGE_FILE_VIEWPORT_LINES: u32 = 1_500;

pub fn compute_lsp_viewport_window(tab: &EditorTab, line_count: u32) -> (u32, u32) {
    if line_count == 0 {
        return (0, 0);
    }
    if line_count <= LARGE_FILE_VIEWPORT_LINES {
        return (0, line_count);
    }
    let (vis_start, vis_end) = tab.editor.visible_line_range().unwrap_or((0, 120));
    let start = vis_start.saturating_sub(80);
    let end = vis_end.saturating_add(120).min(line_count);
    (start, end)
}

fn apply_semantic_tokens_to_tab(
    tab: &mut EditorTab,
    palette: &TokenPalette,
    tokens: &[LspSemanticToken],
) {
    let mut by_line: HashMap<u32, Vec<StyleSpan>> = HashMap::new();
    for tok in tokens {
        if let Some(style_id) =
            palette.style_id_for_lsp_semantic_token(&tok.token_type, &tok.modifiers)
        {
            by_line.entry(tok.line).or_default().push(StyleSpan {
                column: tok.start_char,
                length: tok.length,
                style_id,
            });
        }
    }
    let mut batch: Vec<(u32, Vec<StyleSpan>)> = by_line
        .into_iter()
        .map(|(line, mut spans)| {
            spans.sort_by_key(|s| s.column);
            (line, spans)
        })
        .collect();
    batch.sort_by_key(|(line, _)| *line);
    let _ = tab.editor.clear_highlights_layer(SpanLayer::Semantic);
    if !batch.is_empty() {
        let _ = tab.editor.set_batch_line_spans(SpanLayer::Semantic, &batch);
    }
    tab.render_model = None;
}

fn rebuild_tab_inlay_hints(tab: &mut EditorTab, measurer: &mut dyn TextMeasurer) {
    let mut by_line: BTreeMap<u32, Vec<InlayHint>> = BTreeMap::new();
    for c in &tab.lsp_document_colors {
        by_line
            .entry(c.range.start.line)
            .or_default()
            .push(InlayHint::color(c.range.start.character, c.color.to_argb()));
    }
    for h in &tab.lsp_inlay_hints {
        let mut text = String::new();
        if h.padding_left && !h.label.starts_with(' ') {
            text.push(' ');
        }
        text.push_str(&h.label);
        if h.padding_right && !h.label.ends_with(' ') {
            text.push(' ');
        }
        by_line
            .entry(h.position.line)
            .or_default()
            .push(InlayHint::text(h.position.character, text));
    }
    let batch: Vec<(u32, Vec<InlayHint>)> = by_line
        .into_iter()
        .map(|(line, mut hs)| {
            hs.sort_by_key(|x| {
                let kind_ord = match x.inlay_type {
                    InlayType::Color => 0u8,
                    InlayType::Icon => 1u8,
                    InlayType::Text => 2u8,
                };
                (x.column, kind_ord)
            });
            (line, hs)
        })
        .collect();
    let _ = tab.editor.clear_inlay_hints(measurer);
    if !batch.is_empty() {
        let _ = tab.editor.set_batch_line_inlay_hints(&batch, measurer);
    }
    tab.render_model = None;
}

#[allow(clippy::too_many_arguments)]
fn spawn_lsp_inlay_hints(
    rt: &Runtime,
    client: Arc<LspClient>,
    scope: LspScope,
    uri: String,
    version: i32,
    window: (u32, u32),
    tx: mpsc::UnboundedSender<AppEvent>,
    ctx: Arc<dyn RepaintNotifier>,
) {
    if !client.supports_inlay_hint() || window.1 < window.0 {
        return;
    }
    let range = LspRange {
        start: LspPosition {
            line: window.0,
            character: 0,
        },
        end: LspPosition {
            line: window.1,
            character: 0,
        },
    };
    rt.spawn(async move {
        if let Ok(hints) = client.inlay_hints(&uri, range).await {
            let _ = tx.send(AppEvent::LspInlayHints {
                scope,
                uri,
                version,
                hints,
            });
            ctx.request_repaint();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn spawn_lsp_code_lenses(
    rt: &Runtime,
    client: Arc<LspClient>,
    scope: LspScope,
    uri: String,
    version: i32,
    tx: mpsc::UnboundedSender<AppEvent>,
    ctx: Arc<dyn RepaintNotifier>,
) {
    if !client.supports_code_lens() {
        return;
    }
    rt.spawn(async move {
        if let Ok(mut lenses) = client.code_lenses(&uri).await {
            if client.supports_code_lens_resolve() {
                let mut resolved_count = 0usize;
                for lens in &mut lenses {
                    if lens.title.is_none()
                        && let Some(raw) = lens.raw_lens.as_ref()
                        && resolved_count < 32
                    {
                        resolved_count += 1;
                        if let Ok(Some(resolved)) = client.resolve_code_lens(raw).await {
                            *lens = resolved;
                        }
                    }
                }
            }
            let _ = tx.send(AppEvent::LspCodeLenses {
                scope,
                uri,
                version,
                lenses,
            });
            ctx.request_repaint();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn spawn_lsp_semantic_tokens(
    rt: &Runtime,
    client: Arc<LspClient>,
    scope: LspScope,
    uri: String,
    version: i32,
    is_large_file: bool,
    window: (u32, u32),
    previous_result_id: Option<String>,
    tx: mpsc::UnboundedSender<AppEvent>,
    ctx: Arc<dyn RepaintNotifier>,
) {
    if is_large_file && client.supports_semantic_tokens_range() {
        let range = LspRange {
            start: LspPosition {
                line: window.0,
                character: 0,
            },
            end: LspPosition {
                line: window.1,
                character: 0,
            },
        };
        rt.spawn(async move {
            if let Ok(tokens) = client.semantic_tokens_range(&uri, range).await {
                let _ = tx.send(AppEvent::LspSemanticTokensRange {
                    scope,
                    uri,
                    version,
                    tokens,
                });
                ctx.request_repaint();
            }
        });
        return;
    }

    if let Some(prev_id) = previous_result_id
        && client.supports_semantic_tokens_delta()
    {
        rt.spawn(async move {
            if let Ok(Some(resp)) = client.semantic_tokens_full_delta(&uri, &prev_id).await {
                let (result_id, full_data, edits) = match resp {
                    LspSemanticTokensDeltaResponse::Full { result_id, data } => {
                        (result_id, Some(data), Vec::new())
                    }
                    LspSemanticTokensDeltaResponse::Delta { result_id, edits } => {
                        (result_id, None, edits)
                    }
                };
                let _ = tx.send(AppEvent::LspSemanticTokensPatch {
                    scope,
                    uri,
                    version,
                    result_id,
                    full_data,
                    edits,
                });
                ctx.request_repaint();
            }
        });
        return;
    }

    if client.supports_semantic_tokens() {
        rt.spawn(async move {
            if let Ok((result_id, data)) = client.semantic_tokens_full_raw(&uri).await {
                let _ = tx.send(AppEvent::LspSemanticTokensPatch {
                    scope,
                    uri,
                    version,
                    result_id,
                    full_data: Some(data),
                    edits: Vec::new(),
                });
                ctx.request_repaint();
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_lsp_document_enhancements(
    rt: &Runtime,
    client: Arc<LspClient>,
    scope: LspScope,
    uri: String,
    version: i32,
    line_count: u32,
    viewport_window: (u32, u32),
    previous_semantic_result_id: Option<String>,
    previous_diag_result_id: Option<String>,
    tx: mpsc::UnboundedSender<AppEvent>,
    ctx: Arc<dyn RepaintNotifier>,
) {
    if client.supports_folding_range() {
        let client_f = Arc::clone(&client);
        let uri_f = uri.clone();
        let tx_f = tx.clone();
        let ctx_f = ctx.clone();
        rt.spawn(async move {
            if let Ok(ranges) = client_f.folding_ranges(&uri_f).await {
                let _ = tx_f.send(AppEvent::LspFoldingRanges {
                    scope,
                    uri: uri_f,
                    version,
                    ranges,
                });
                ctx_f.request_repaint();
            }
        });
    }
    if client.supports_inlay_hint() && line_count > 0 {
        spawn_lsp_inlay_hints(
            rt,
            Arc::clone(&client),
            scope,
            uri.clone(),
            version,
            viewport_window,
            tx.clone(),
            ctx.clone(),
        );
    }
    if client.supports_document_color() {
        let client_col = Arc::clone(&client);
        let uri_col = uri.clone();
        let tx_col = tx.clone();
        let ctx_col = ctx.clone();
        rt.spawn(async move {
            if let Ok(colors) = client_col.document_colors(&uri_col).await {
                let _ = tx_col.send(AppEvent::LspDocumentColors {
                    scope,
                    uri: uri_col,
                    version,
                    colors,
                });
                ctx_col.request_repaint();
            }
        });
    }
    if client.supports_pull_diagnostics() {
        spawn_lsp_pull_diagnostics(
            rt,
            Arc::clone(&client),
            scope,
            uri.clone(),
            previous_diag_result_id,
            tx.clone(),
            ctx.clone(),
        );
    }
    if client.supports_document_link() {
        let client_l = Arc::clone(&client);
        let uri_l = uri.clone();
        let tx_l = tx.clone();
        let ctx_l = ctx.clone();
        rt.spawn(async move {
            if let Ok(mut links) = client_l.document_links(&uri_l).await {
                if client_l.supports_document_link_resolve() {
                    let mut resolved_count = 0usize;
                    for link in &mut links {
                        if link.target.is_none()
                            && let Some(raw) = link.raw_link.as_ref()
                            && resolved_count < 24
                        {
                            resolved_count += 1;
                            if let Ok(Some(resolved)) = client_l.resolve_document_link(raw).await {
                                *link = resolved;
                            }
                        }
                    }
                }
                let _ = tx_l.send(AppEvent::LspDocumentLinks {
                    scope,
                    uri: uri_l,
                    version,
                    links,
                });
                ctx_l.request_repaint();
            }
        });
    }
    spawn_lsp_code_lenses(
        rt,
        Arc::clone(&client),
        scope,
        uri.clone(),
        version,
        tx.clone(),
        ctx.clone(),
    );
    spawn_lsp_semantic_tokens(
        rt,
        client,
        scope,
        uri,
        version,
        line_count > LARGE_FILE_VIEWPORT_LINES,
        viewport_window,
        previous_semantic_result_id,
        tx,
        ctx,
    );
}

/// Converts VS Code snippet choice syntax `${N|first,second|}` into SweetEditor's
/// `${N:first}` tabstop form while preserving `$N`, `${N}`, `${N:default}`, and escapes.
pub fn normalize_snippet_for_sweeteditor(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            out.push('\\');
            out.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }
        if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 2 && j < bytes.len() && bytes[j] == b'|' {
                let num = &raw[i + 2..j];
                let rest = &raw[j + 1..];
                if let Some(end_rel) = rest.find("|}") {
                    let choices = &rest[..end_rel];
                    let first = choices.split(',').next().unwrap_or("");
                    out.push_str("${");
                    out.push_str(num);
                    out.push(':');
                    out.push_str(first);
                    out.push('}');
                    i = j + 1 + end_rel + 2;
                    continue;
                }
            }
        }
        let ch = raw[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Parses a `file://` document link target with optional `#L12`, `#L12C4`, `#12,4`, or `#L12,4`
/// fragment into `(path, 0_based_line, 0_based_col)`.
pub fn parse_file_link_target(target: &str, is_remote: bool) -> Option<(String, usize, usize)> {
    if !target.starts_with("file://") {
        return None;
    }
    let (base_uri, fragment) = match target.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (target, None),
    };
    let path = uri_to_path(base_uri, is_remote);
    let (mut line, mut col) = (0usize, 0usize);
    if let Some(frag) = fragment {
        let trimmed = frag.trim_start_matches(['L', 'l']);
        if let Some((l_str, c_str)) = trimmed.split_once([',', ':', 'C', 'c']) {
            if let Ok(l) = l_str.parse::<usize>() {
                line = l.saturating_sub(1);
            }
            let c_clean = c_str.trim_start_matches(['C', 'c', 'L', 'l']);
            if let Ok(c) = c_clean.parse::<usize>() {
                col = c.saturating_sub(1);
            }
        } else if let Ok(l) = trimmed.parse::<usize>() {
            line = l.saturating_sub(1);
        }
    }
    Some((path, line, col))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_vscode_snippet_placeholders_cleanly() {
        assert_eq!(
            strip_vscode_snippet_placeholders("fn ${1:main}(${2:arg}: ${3|i32,u64|}) {\n    $0\n}"),
            "fn main(arg: i32) {\n    \n}"
        );
        assert_eq!(
            strip_vscode_snippet_placeholders("price = \\$100; ${1:val}"),
            "price = $100; val"
        );
    }

    #[test]
    fn grammar_conflict_requires_explicit_user_choice_for_any_two_matching_plugins() {
        let vs_a = GrammarChoice {
            id: "rust-lang.rust-analyzer::textmate::source.rust".into(),
            plugin_name: "rust-analyzer".into(),
            engine: GrammarBackend::TextMate,
            syntax_key: "source.rust".into(),
        };
        let vs_b = GrammarChoice {
            id: "other.rust-syntax::textmate::source.rust".into(),
            plugin_name: "Rust Syntax".into(),
            engine: GrammarBackend::TextMate,
            syntax_key: "source.rust".into(),
        };
        let sl = GrammarChoice {
            id: "yare.rust::sweetline::rust".into(),
            plugin_name: "Yare Rust".into(),
            engine: GrammarBackend::SweetLine,
            syntax_key: "rust".into(),
        };

        // Single plugin activates automatically
        let (picked, conflict) = resolve_grammar_selection(std::slice::from_ref(&vs_a), None);
        assert!(!conflict);
        assert_eq!(picked, Some(vs_a.clone()));

        // Two competing VS Code TextMate plugins -> unresolved conflict until user chooses!
        let two_vs = vec![vs_a.clone(), vs_b.clone()];
        let (picked, conflict) = resolve_grammar_selection(&two_vs, None);
        assert!(conflict);
        assert!(picked.is_none());

        // User chooses plugin B -> conflict resolved cleanly
        let (picked, conflict) = resolve_grammar_selection(&two_vs, Some(&vs_b.id));
        assert!(!conflict);
        assert_eq!(picked, Some(vs_b.clone()));

        // Mixed SweetLine + TextMate -> also prompts user when no preference saved
        let mixed = vec![sl.clone(), vs_a.clone()];
        let (picked, conflict) = resolve_grammar_selection(&mixed, None);
        assert!(conflict);
        assert!(picked.is_none());

        // User explicitly disables highlighting (`__none__`) -> resolved with None
        let (picked, conflict) = resolve_grammar_selection(&mixed, Some("__none__"));
        assert!(!conflict);
        assert!(picked.is_none());

        // User picks SweetLine -> SweetLine selected cleanly
        let (picked, conflict) = resolve_grammar_selection(&mixed, Some(&sl.id));
        assert!(!conflict);
        assert_eq!(picked, Some(sl));
    }

    /// Live OpenVSX smoke test: fetches a real third-party VS Code theme `.vsix` and a real
    /// language grammar `.vsix` from `https://open-vsx.org/api`, unpacks them, applies the theme
    /// dynamically, compiles the TextMate grammar, and verifies syntax span generation.
    #[test]
    #[ignore]
    fn live_openvsx_downloads_and_loads_real_theme_and_grammar_vsix() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let tmp = std::env::temp_dir().join(format!("yare-live-ovsx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        rt.block_on(async {
            // 1. Live search & install a real popular VS Code color theme from OpenVSX
            let theme_res = search_openvsx(
                yare_plugin::DEFAULT_OPENVSX_URL,
                "one-dark-pro",
                Some("Themes"),
                3,
            )
            .await
            .expect("OpenVSX theme search failed");
            let theme_ext = theme_res
                .extensions
                .first()
                .expect("expected at least one OpenVSX theme result");
            let theme_bytes = download_vsix(&theme_ext.download_url)
                .await
                .expect("theme .vsix download failed");
            let (theme_manifest, _) =
                install_vsix_bytes(&tmp, &theme_bytes).expect("theme .vsix unpack failed");
            assert!(
                !theme_manifest.themes.is_empty(),
                "expected theme contributions in {}",
                theme_manifest.id
            );

            // 2. Live search & install a real third-party language grammar from OpenVSX (e.g. Zig)
            let lang_res = search_openvsx(
                yare_plugin::DEFAULT_OPENVSX_URL,
                "vscode-zig",
                Some("Programming Languages"),
                3,
            )
            .await
            .expect("OpenVSX language search failed");
            let lang_ext = lang_res
                .extensions
                .first()
                .expect("expected at least one OpenVSX language result");
            let lang_bytes = download_vsix(&lang_ext.download_url)
                .await
                .expect("language .vsix download failed");
            let (lang_manifest, _) =
                install_vsix_bytes(&tmp, &lang_bytes).expect("language .vsix unpack failed");
            assert!(
                !lang_manifest.grammars.is_empty(),
                "expected grammar contributions in {}",
                lang_manifest.id
            );
        });

        let reg = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        assert_eq!(reg.plugins().len(), 2);

        // Apply loaded `.vsix` theme dynamically to both UiTheme & TokenPalette
        let themes = reg.all_themes();
        assert!(!themes.is_empty());
        let loaded_theme = reg.load_theme(&themes[0].id).expect("load_theme failed");
        let ui_theme = WorkbenchTheme::from_vscode_theme(&loaded_theme);
        assert_ne!(ui_theme.bg_editor, crate::theme::Rgba::TRANSPARENT);
        let rules: Vec<TokenColorRuleInput> = loaded_theme
            .token_colors
            .iter()
            .map(|r| TokenColorRuleInput {
                scopes: r.scopes.clone(),
                foreground: r.foreground.clone(),
                background: r.background.clone(),
                font_style: r.font_style.clone(),
            })
            .collect();
        let palette = TokenPalette::from_vscode_rules(&rules);
        assert!(!palette.sweeteditor_styles().is_empty());

        // Compile real third-party `.tmLanguage.json` from OpenVSX and highlight real Zig code!
        let specs: Vec<ExternalGrammarSpec> = reg
            .all_grammars()
            .into_iter()
            .map(|g| ExternalGrammarSpec {
                id: g.id,
                backend: match g.engine {
                    GrammarEngine::SweetLine => GrammarBackend::SweetLine,
                    GrammarEngine::TextMate => GrammarBackend::TextMate,
                },
                language_id: g.language_id,
                syntax_key: g.syntax_key,
                path: g.path,
                inline_style: g.inline_style,
                macros: g.macros,
                extensions: g.extensions,
                filenames: g.filenames,
            })
            .collect();
        let mut engine = SyntaxEngine::new();
        let warnings = engine.rebuild(&specs, &palette);
        assert!(
            engine.loaded_grammar_count() >= 1,
            "failed to compile real OpenVSX grammar; warnings={warnings:?}"
        );

        let matches = reg.matching_grammars_for_path("/repo/main.zig");
        assert_eq!(matches.len(), 1, "expected .zig grammar resolved from OpenVSX .vsix");
        let sample = "const std = @import(\"std\");\npub fn main() void {\n    // hello\n    const x: u32 = 42;\n}\n";
        let spans = engine.highlight_with_grammar(&matches[0].id, sample, &palette);
        assert!(
            spans.len() >= 3,
            "expected rich syntax spans from real OpenVSX Zig grammar + One Dark Pro theme, got {spans:?}"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resolve_lsp_fold_regions_combines_lsp317_and_external_plugin_rules() {
        let doc = Document::from_utf8(
            "import java.lang.String;\nimport java.util.List;\n/* license\n * MIT\n */\n",
        );
        let rules = vec![
            FoldRule {
                languages: vec!["java".into()],
                kind: Some("imports".into()),
                prefix: Some("import".into()),
                ..Default::default()
            },
            FoldRule {
                languages: vec!["java".into()],
                kind: Some("comment".into()),
                prefix: Some("/*".into()),
                collapsed_text: Some("… */".into()),
                ..Default::default()
            },
        ];

        let ranges = vec![
            // Server only returns `kind = "imports"` -> plugin rule truncates after `import`
            LspFoldingRange {
                start_line: 0,
                start_character: None,
                end_line: 1,
                end_character: None,
                kind: Some("imports".into()),
                collapsed_text: None,
            },
            // Server explicitly supplies LSP 3.17 `collapsedText` -> server value takes priority
            LspFoldingRange {
                start_line: 2,
                start_character: Some(2),
                end_line: 4,
                end_character: None,
                kind: Some("comment".into()),
                collapsed_text: Some("license...".into()),
            },
        ];

        let resolved = resolve_lsp_fold_regions(&ranges, Some(&doc), &rules);
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].start_line, 0);
        assert_eq!(resolved[0].end_line, 1);
        assert_eq!(resolved[0].start_column, Some(6));
        assert_eq!(
            resolved[0].end_column,
            Some(sweeteditor::FOLD_TAIL_HIDDEN as u32)
        );
        assert_eq!(resolved[0].collapsed_text, None);

        assert_eq!(resolved[1].start_line, 2);
        assert_eq!(resolved[1].end_line, 4);
        assert_eq!(resolved[1].start_column, Some(2));
        assert_eq!(
            resolved[1].end_column,
            Some(sweeteditor::FOLD_TAIL_HIDDEN as u32)
        );
        assert_eq!(resolved[1].collapsed_text.as_deref(), Some("license..."));
    }

    #[test]
    fn format_diagnostic_with_related_appends_file_and_line_notes() {
        let diag = LspDiagnostic {
            range: LspRange {
                start: LspPosition { line: 4, character: 2 },
                end: LspPosition { line: 4, character: 8 },
            },
            severity: LspSeverity::Error,
            code: Some("E0382".into()),
            source: Some("rustc".into()),
            message: "use of moved value: `buf`".into(),
            related: vec![yare_lsp::LspDiagnosticRelated {
                location: yare_lsp::LspLocation {
                    uri: "file:///workspace/src/main.rs".into(),
                    range: LspRange {
                        start: LspPosition { line: 1, character: 8 },
                        end: LspPosition { line: 1, character: 11 },
                    },
                },
                message: "value moved here".into(),
            }],
        };
        let formatted = format_diagnostic_with_related(&diag, true);
        assert!(formatted.contains("use of moved value: `buf`"));
        assert!(formatted.contains("main.rs:2 — value moved here"));
    }

    #[test]
    fn normalizes_vscode_choice_snippets_and_parses_file_link_fragments() {
        assert_eq!(
            normalize_snippet_for_sweeteditor("fn ${1:run}() -> ${2|Result,Option|} { $0 }"),
            "fn ${1:run}() -> ${2:Result} { $0 }"
        );
        assert_eq!(
            normalize_snippet_for_sweeteditor("cost = \\$10; ${1:val}"),
            "cost = \\$10; ${1:val}"
        );

        assert_eq!(
            parse_file_link_target("file:///workspace/src/lib.rs#L12C5", true),
            Some(("/workspace/src/lib.rs".into(), 11, 4))
        );
        assert_eq!(
            parse_file_link_target("file:///workspace/src/lib.rs#20,3", true),
            Some(("/workspace/src/lib.rs".into(), 19, 2))
        );
        assert_eq!(
            parse_file_link_target("https://example.com/docs", true),
            None
        );
    }

    #[test]
    fn workspace_state_tracks_multi_root_and_avoids_sibling_prefix_false_positives() {
        assert!(path_is_within_root("/home/dev/proj/src/main.rs", "/home/dev/proj", true));
        assert!(path_is_within_root("/home/dev/proj", "/home/dev/proj/", true));
        assert!(!path_is_within_root("/home/dev/proj-extra/main.rs", "/home/dev/proj", true));

        let mut ws = WorkspaceState::default();
        ws.set_single_root("/home/dev/proj".into());
        assert!(ws.add_folder("/home/dev/proj/crates/app".into()));
        assert!(!ws.add_folder("/home/dev/proj".into()));
        assert_eq!(
            ws.matching_root_for("/home/dev/proj/crates/app/src/lib.rs", true),
            Some("/home/dev/proj/crates/app")
        );
        assert!(!ws.contains_path("/home/dev/other/lib.rs", true));
        let lsp_folders: Vec<LspWorkspaceFolder> = ws
            .folders
            .iter()
            .map(|p| LspWorkspaceFolder::from_path(p, true))
            .collect();
        assert_eq!(lsp_folders.len(), 2);
        assert_eq!(lsp_folders[0].name, "proj");
        assert_eq!(lsp_folders[1].uri, "file:///home/dev/proj/crates/app");
    }
}
