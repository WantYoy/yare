use std::collections::{HashMap, HashSet};
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use sweeteditor::{Editor, EditorRenderModel, SearchOptions, SearchState, TextChange};
use yare_lsp::{
    LspCallHierarchyCall, LspCallHierarchyItem, LspClient, LspCodeAction, LspCodeLens,
    LspColorInfo, LspCompletionItem, LspDiagnostic, LspDocumentHighlight, LspDocumentLink,
    LspDocumentSymbol, LspFileChangeType, LspFoldingRange, LspHover, LspInlayHint, LspLocation,
    LspProgress, LspRange, LspRefreshKind, LspSemanticToken, LspSemanticTokensEdit, LspSeverity,
    LspSignatureHelp, LspTextEdit, LspWorkspaceEdit, LspWorkspaceSymbol,
};
use yare_plugin::{
    DualBinaryProbeResult, LspBinarySource, OpenVsxExtension, OpenVsxExtensionDetails,
    TargetEnvironment, UpstreamVersionInfo,
};
use yare_remote::{
    ConnectionInfo, HostKeyPrompt, HostProfile, MachineInfo, PtyWriter, RemoteBackend, RemoteEntry,
};
use yare_syntax::{GrammarBackend, SweetLineSession};

use crate::dialogs::DialogOutcome;

/// Candidate syntax highlight plugin matching an open file (used for per-file conflict selection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarChoice {
    pub id: String,
    pub plugin_name: String,
    pub engine: GrammarBackend,
    pub syntax_key: String,
}

impl GrammarChoice {
    pub fn engine_label(&self) -> &'static str {
        match self.engine {
            GrammarBackend::SweetLine => "SweetLine",
            GrammarBackend::TextMate => "TextMate",
        }
    }

    pub fn display_label(&self) -> String {
        format!("{} [{}]", self.plugin_name, self.engine_label())
    }
}

/// Maximum file size opened directly without confirmation (10 MiB).
pub const MAX_DIRECT_OPEN_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabSource {
    Untitled { index: u64 },
    Local(PathBuf),
    Remote(String),
}

impl TabSource {
    pub fn is_remote(&self) -> bool {
        matches!(self, Self::Remote(_))
    }

    pub fn display_path(&self) -> String {
        match self {
            Self::Untitled { index } => format!("Untitled-{index}"),
            Self::Local(p) => p.to_string_lossy().into_owned(),
            Self::Remote(p) => p.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExplorerMode {
    #[default]
    Local,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarView {
    #[default]
    Explorer,
    Plugins,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PluginsPanelTab {
    #[default]
    Installed,
    OpenVsx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ExtensionDetailTab {
    #[default]
    Details,
    Features,
    LspRemote,
}

pub struct ExtensionDetailState {
    pub extension_id: String,
    pub active_tab: ExtensionDetailTab,
    pub local_readme: Option<String>,
    pub openvsx_stub: Option<OpenVsxExtension>,
    pub openvsx_details: Option<OpenVsxExtensionDetails>,
    pub loading_openvsx: bool,
    pub openvsx_error: Option<String>,
    // Editable `yare-lsp.toml` form fields inside the `LSP & Remote` sub-tab
    pub lsp_command: String,
    pub lsp_args: String,
    pub lsp_languages: String,
    pub lsp_triggers: String,
    pub lsp_install_cmd: String,
    pub lsp_binary_source: LspBinarySource,
    pub lsp_target_version: String,
    pub lsp_auto_check_updates: bool,
}

#[derive(Default)]
pub struct PluginFormState {
    pub active_tab: PluginsPanelTab,
    pub open: bool,
    pub search: String,
    pub id: String,
    pub name: String,
    pub language_id: String,
    pub extensions: String,
    pub command: String,
    pub args: String,
    pub error: Option<String>,
    // Per-extension companion LSP editor (`yare-lsp.toml`)
    pub lsp_edit_plugin_id: Option<String>,
    pub lsp_edit_command: String,
    pub lsp_edit_args: String,
    pub lsp_edit_triggers: String,
    // Live OpenVSX Registry browser
    pub openvsx_query: String,
    pub openvsx_category: String,
    pub openvsx_results: Vec<OpenVsxExtension>,
    pub openvsx_total: u64,
    pub openvsx_loading: bool,
    pub openvsx_loaded_once: bool,
    pub openvsx_error: Option<String>,
    pub installing_ids: HashSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BottomPanelTab {
    Problems,
    References,
    #[default]
    Terminal,
}

#[derive(Debug, Clone)]
pub struct ReferenceEntry {
    pub path: String,
    pub is_remote: bool,
    pub line: usize,
    pub column: usize,
}

#[derive(Default)]
pub struct SignatureHelpPopupState {
    pub open: bool,
    pub tab_path: String,
    pub line: usize,
    pub col: usize,
    pub help: Option<LspSignatureHelp>,
}

#[derive(Default)]
pub struct CodeActionPopupState {
    pub open: bool,
    pub tab_path: String,
    pub line: usize,
    pub col: usize,
    pub actions: Vec<LspCodeAction>,
    pub selected: usize,
}

#[derive(Default)]
pub struct RenameModalState {
    pub open: bool,
    pub tab_idx: usize,
    pub scope: Option<LspScope>,
    pub uri: String,
    pub line: usize,
    pub col: usize,
    pub new_name: String,
    pub request_focus: bool,
}

#[derive(Default)]
pub struct SymbolOutlineState {
    pub open: bool,
    pub tab_path: String,
    pub query: String,
    pub symbols: Vec<LspDocumentSymbol>,
    pub selected: usize,
    pub request_focus: bool,
}

#[derive(Default)]
pub struct WorkspaceSymbolState {
    pub open: bool,
    pub scope: Option<LspScope>,
    pub query: String,
    pub last_queried: String,
    pub query_changed_at: Option<Instant>,
    pub results: Vec<LspWorkspaceSymbol>,
    pub selected: usize,
    pub request_focus: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CallHierarchyDirection {
    #[default]
    Incoming,
    Outgoing,
}

#[derive(Default)]
pub struct CallHierarchyState {
    pub open: bool,
    pub scope: Option<LspScope>,
    pub root: Option<LspCallHierarchyItem>,
    pub direction: CallHierarchyDirection,
    pub calls: Vec<LspCallHierarchyCall>,
    pub selected: usize,
    pub loading: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceState {
    /// Ordered workspace root folders (`folders[0]` is the primary root).
    pub folders: Vec<String>,
}

impl WorkspaceState {
    pub fn primary_root(&self) -> Option<&str> {
        self.folders.first().map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    pub fn set_single_root(&mut self, root: String) {
        self.folders.clear();
        let trimmed = root.trim();
        if !trimmed.is_empty() {
            self.folders.push(trimmed.to_string());
        }
    }

    pub fn add_folder(&mut self, root: String) -> bool {
        let trimmed = root.trim();
        if trimmed.is_empty() {
            return false;
        }
        if self.folders.iter().any(|f| f == trimmed) {
            return false;
        }
        self.folders.push(trimmed.to_string());
        true
    }

    pub fn remove_folder(&mut self, root: &str) -> bool {
        let before = self.folders.len();
        self.folders.retain(|f| f != root);
        self.folders.len() != before
    }

    pub fn close(&mut self) {
        self.folders.clear();
    }

    /// Returns the deepest workspace folder containing `path` (if any).
    pub fn matching_root_for(&self, path: &str, is_remote: bool) -> Option<&str> {
        self.folders
            .iter()
            .filter(|root| path_is_within_root(path, root, is_remote))
            .max_by_key(|root| root.len())
            .map(String::as_str)
    }

    pub fn contains_path(&self, path: &str, is_remote: bool) -> bool {
        self.matching_root_for(path, is_remote).is_some()
    }
}

/// Checks whether `path` equals or is nested inside `root` without matching sibling prefixes
/// (e.g. `/proj-extra/a.rs` is NOT inside `/proj`).
pub fn path_is_within_root(path: &str, root: &str, is_remote: bool) -> bool {
    let norm = |s: &str| {
        let mut out = if is_remote {
            s.to_string()
        } else {
            s.replace('\\', "/")
        };
        while out.len() > 1 && out.ends_with('/') {
            out.pop();
        }
        if !is_remote && cfg!(windows) {
            out.to_ascii_lowercase()
        } else {
            out
        }
    };
    let p = norm(path);
    let r = norm(root);
    if r.is_empty() {
        return false;
    }
    if r == "/" {
        return p.starts_with('/');
    }
    p == r || p.strip_prefix(&r).is_some_and(|rest| rest.starts_with('/'))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LspScope {
    Local,
    Remote,
}

/// Unique key per running LSP instance: `(Local | Remote, plugin_id)`.
pub type LspKey = (LspScope, String);

pub enum LspServerSlot {
    Starting {
        plugin_name: String,
        workspace_roots: Vec<String>,
    },
    Ready {
        client: Arc<LspClient>,
        server_name: String,
        workspace_roots: Vec<String>,
    },
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct LspProgressEntry {
    pub title: String,
    pub message: Option<String>,
    pub percentage: Option<u32>,
    pub updated_at: Instant,
}

#[derive(Default)]
pub struct CompletionPopupState {
    pub open: bool,
    pub tab_path: String,
    pub anchor_line: usize,
    pub anchor_col: usize,
    pub items: Vec<LspCompletionItem>,
    pub selected: usize,
    pub request_seq: u64,
    /// Debounce timer for automatic identifier completion while typing (e.g. `ed` -> `editor`).
    pub auto_trigger_at: Option<Instant>,
}

#[derive(Default)]
pub struct HoverPopupState {
    pub open: bool,
    pub tab_path: String,
    pub line: usize,
    pub col: usize,
    pub contents: String,
    pub diagnostics: Vec<(LspSeverity, String)>,
    /// True when opened by mouse dwell (auto-closes when pointer leaves symbol & popup).
    pub from_mouse: bool,
    /// Last hovered screen pointer coordinate `[x, y]` in logical points.
    pub pointer_pos: Option<[f32; 2]>,
    pub pointer_still_since: Option<Instant>,
    pub queried_pos: Option<(usize, usize)>,
    /// Last rendered popup bounding box `[min_x, min_y, max_x, max_y]` in logical points.
    pub popup_rect: Option<[f32; 4]>,
}

pub struct PendingGoto {
    pub path: String,
    pub is_remote: bool,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogKind {
    OpenFile,
    OpenFolder,
    AddWorkspaceFolder,
    SaveAs { tab_index: usize },
    ImportExtension,
}

pub struct PathPromptState {
    pub kind: DialogKind,
    pub input: String,
    pub request_focus: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspBinaryStatus {
    Checking,
    Probed(DualBinaryProbeResult),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspUpstreamStatus {
    Checking,
    Latest(UpstreamVersionInfo),
    Unavailable,
}

pub enum AppEvent {
    DialogFinished {
        kind: DialogKind,
        outcome: DialogOutcome,
    },
    HostKeyPrompt(HostKeyPrompt),
    RelayMachinesLoaded(Vec<MachineInfo>),
    RelayMachinesFailed(String),
    Connected {
        backend: Arc<dyn RemoteBackend>,
        info: ConnectionInfo,
        root_entries: Vec<RemoteEntry>,
    },
    ConnectFailed(String),
    Disconnected,
    DirListed {
        path: String,
        entries: Vec<RemoteEntry>,
    },
    DirListFailed {
        path: String,
        error: String,
    },
    FileLoaded {
        path: String,
        content: String,
    },
    FileLoadFailed {
        path: String,
        error: String,
    },
    FileSaved {
        path: String,
    },
    FileSaveFailed {
        path: String,
        error: String,
    },
    FsMutationDone {
        parent_dir: String,
        message: String,
        watched_changes: Vec<(String, LspFileChangeType)>,
    },
    FsMutationFailed(String),
    TerminalOpened {
        id: u64,
        title: String,
        writer: PtyWriter,
        initial_command: Option<String>,
    },
    TerminalOutput {
        id: u64,
        bytes: Vec<u8>,
    },
    TerminalExited {
        id: u64,
        exit_code: Option<u32>,
    },
    TerminalError(String),
    // Universal Local & Remote LSP events
    LspServerReady {
        key: LspKey,
        client: Arc<LspClient>,
        server_name: String,
        workspace_roots: Vec<String>,
    },
    RemoteProjectRootResolved {
        tab_path: String,
        plugin_id: String,
        root_dir: String,
        open_as_workspace: bool,
    },
    RemoteEnvProbed(TargetEnvironment),
    LspBinaryChecked {
        key: LspKey,
        probe: DualBinaryProbeResult,
    },
    LspUpstreamChecked {
        plugin_id: String,
        latest: Option<UpstreamVersionInfo>,
    },
    LspInstallFinished {
        plugin_id: String,
        plugin_name: String,
        scope: LspScope,
        ok: bool,
        detail: String,
    },
    LspSandboxUninstalled {
        plugin_id: String,
        plugin_name: String,
        scope: LspScope,
        ok: bool,
        detail: String,
    },
    LspServerFailed {
        key: LspKey,
        error: String,
    },
    LspServerExited {
        key: LspKey,
    },
    LspDiagnostics {
        scope: LspScope,
        uri: String,
        diagnostics: Vec<LspDiagnostic>,
    },
    LspPullDiagnostics {
        scope: LspScope,
        uri: String,
        result_id: Option<String>,
        diagnostics: Option<Vec<LspDiagnostic>>,
    },
    LspProgress {
        key: LspKey,
        progress: LspProgress,
    },
    LspCompletions {
        request_seq: u64,
        tab_path: String,
        line: usize,
        col: usize,
        items: Vec<LspCompletionItem>,
    },
    LspHoverResult {
        tab_path: String,
        line: usize,
        col: usize,
        from_mouse: bool,
        hover: Option<LspHover>,
    },
    LspDefinitionResult {
        scope: LspScope,
        locations: Vec<LspLocation>,
    },
    LspFormatResult {
        tab_path: String,
        edits: Vec<LspTextEdit>,
    },
    LspFoldingRanges {
        scope: LspScope,
        uri: String,
        version: i32,
        ranges: Vec<LspFoldingRange>,
    },
    LspInlayHints {
        scope: LspScope,
        uri: String,
        version: i32,
        hints: Vec<LspInlayHint>,
    },
    LspDocumentHighlights {
        scope: LspScope,
        uri: String,
        line: usize,
        col: usize,
        highlights: Vec<LspDocumentHighlight>,
    },
    LspSignatureHelpResult {
        tab_path: String,
        line: usize,
        col: usize,
        help: Option<LspSignatureHelp>,
    },
    LspCodeActionsResult {
        tab_path: String,
        line: usize,
        col: usize,
        actions: Vec<LspCodeAction>,
    },
    LspWorkspaceEditReady {
        scope: LspScope,
        edit: LspWorkspaceEdit,
        toast: String,
    },
    LspPrepareRenameResult {
        tab_idx: usize,
        scope: LspScope,
        uri: String,
        line: usize,
        col: usize,
        placeholder: String,
    },
    LspReferencesResult {
        scope: LspScope,
        title: String,
        locations: Vec<LspLocation>,
        jump_if_single: bool,
    },
    LspDocumentSymbolsResult {
        tab_path: String,
        symbols: Vec<LspDocumentSymbol>,
    },
    LspWorkspaceSymbolsResult {
        scope: LspScope,
        query: String,
        symbols: Vec<LspWorkspaceSymbol>,
    },
    LspDocumentLinks {
        scope: LspScope,
        uri: String,
        version: i32,
        links: Vec<LspDocumentLink>,
    },
    LspCodeLenses {
        scope: LspScope,
        uri: String,
        version: i32,
        lenses: Vec<LspCodeLens>,
    },
    LspRefresh {
        key: LspKey,
        kind: LspRefreshKind,
    },
    LspSemanticTokensPatch {
        scope: LspScope,
        uri: String,
        version: i32,
        result_id: Option<String>,
        full_data: Option<Vec<u32>>,
        edits: Vec<LspSemanticTokensEdit>,
    },
    LspSemanticTokensRange {
        scope: LspScope,
        uri: String,
        version: i32,
        tokens: Vec<LspSemanticToken>,
    },
    LspDocumentColors {
        scope: LspScope,
        uri: String,
        version: i32,
        colors: Vec<LspColorInfo>,
    },
    LspSelectionRangesResult {
        tab_path: String,
        line: usize,
        col: usize,
        ranges: Vec<LspRange>,
    },
    LspCallHierarchyReady {
        scope: LspScope,
        root: LspCallHierarchyItem,
        direction: CallHierarchyDirection,
        calls: Vec<LspCallHierarchyCall>,
    },
    LspOnTypeFormatResult {
        tab_path: String,
        version: i32,
        edits: Vec<LspTextEdit>,
    },
    LspAdditionalEdits {
        tab_path: String,
        edits: Vec<LspTextEdit>,
    },
    RemoteWorkspaceEditDone {
        message: String,
    },
    // OpenVSX & .vsix dynamic extension loading events
    OpenVsxSearchFinished {
        total_size: u64,
        extensions: Vec<OpenVsxExtension>,
    },
    OpenVsxSearchFailed(String),
    OpenVsxDetailsLoaded {
        extension_id: String,
        details: Box<OpenVsxExtensionDetails>,
    },
    OpenVsxDetailsFailed {
        extension_id: String,
        error: String,
    },
    VsixInstallFinished {
        id: String,
        name: String,
        first_theme_id: Option<String>,
    },
    VsixInstallFailed {
        id: String,
        error: String,
    },
}

pub struct EditorTab {
    pub source: TabSource,
    pub path: String,
    pub title: String,
    /// Dynamic language identifier resolved solely from installed `.vsix` / `.yare` plugins.
    pub language_id: Option<String>,
    /// Display name for the status bar (from installed plugin or `"Plain Text"`).
    pub language_name: String,
    /// Selected syntax grammar ID (explicitly chosen by user when 2+ plugins match this file).
    pub active_grammar_id: Option<String>,
    pub active_grammar_engine: Option<GrammarBackend>,
    pub active_grammar_label: String,
    /// All enabled syntax highlighters matching this tab's file path.
    pub grammar_candidates: Vec<GrammarChoice>,
    /// True when 2+ highlighters match this file and the user has not chosen one yet.
    pub grammar_conflict_unresolved: bool,
    /// Per-tab incremental SweetLine session when `active_grammar_engine == Some(SweetLine)`.
    pub sweetline_session: Option<SweetLineSession>,
    pub sweetline_viewport_dirty: bool,
    pub sweetline_last_viewport: Option<(u32, u32)>,
    pub pending_text_changes: Vec<TextChange>,
    /// Ordered UTF-16 edits queued since the last `textDocument/didChange` flush.
    pub pending_lsp_changes: Vec<TextChange>,
    /// Set when an edit could not be represented as incremental deltas; forces full sync once.
    pub lsp_force_full_sync: bool,
    pub editor: Editor,
    pub render_model: Option<EditorRenderModel>,
    pub dirty: bool,
    pub saving: bool,
    pub needs_highlight: bool,
    pub last_edit_at: Option<Instant>,
    pub last_viewport: (i32, i32),
    pub ime_preedit: String,
    pub cursor_blink_epoch: Instant,
    pub ensure_cursor_comfort: bool,
    // LSP synchronization & live diagnostics
    pub lsp_uri: Option<String>,
    pub lsp_version: i32,
    pub lsp_opened: bool,
    pub lsp_dirty_sync: bool,
    pub lsp_folding_active: bool,
    pub lsp_diagnostic_result_id: Option<String>,
    pub last_lsp_edit_at: Option<Instant>,
    pub last_highlight_cursor: Option<(usize, usize)>,
    pub highlight_pending_since: Option<Instant>,
    pub diagnostics: Vec<LspDiagnostic>,
    /// Active resolved CodeLens entries indexed by 1-based `command_id` (`id - 1`).
    pub code_lenses: Vec<LspCodeLens>,
    /// Cached `resultId` + raw relative u32 stream for LSP `semanticTokens/full/delta`.
    pub lsp_semantic_result_id: Option<String>,
    pub lsp_semantic_raw_data: Vec<u32>,
    /// Cached LSP inlay hints & document colors merged cleanly into SweetEditor's inlay layer.
    pub lsp_inlay_hints: Vec<LspInlayHint>,
    pub lsp_document_colors: Vec<LspColorInfo>,
    /// Last viewport window `[start_line, end_line]` fetched for large-file viewport-scoped enhancements.
    pub lsp_viewport_enhancements_range: Option<(u32, u32)>,
    /// Cached nested semantic selection chain (`Alt+Shift+Right` / `Alt+Shift+Left`).
    pub selection_range_chain: Vec<LspRange>,
    pub selection_range_idx: usize,
    /// Tracks whether a primary mouse press originating inside this editor canvas is still held,
    /// ensuring `MouseUp` is always delivered even when released outside the canvas or window.
    pub mouse_primary_down: bool,
}

/// Extracts the identifier prefix immediately preceding the active caret in `tab`.
pub fn extract_identifier_prefix(tab: &EditorTab) -> String {
    let Some(doc) = tab.editor.document() else {
        return String::new();
    };
    let pos = tab.editor.cursor_position();
    let line_idx = pos.line.max(0) as usize;
    let col_utf16 = pos.column.max(0) as usize;
    let text = doc.text_utf8();
    let Some(line_str) = text.split('\n').nth(line_idx) else {
        return String::new();
    };
    let line_clean = line_str.strip_suffix('\r').unwrap_or(line_str);
    let byte_end = utf16_col_to_byte_idx(line_clean, col_utf16);
    let before = &line_clean[..byte_end];
    let start = before
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map(|i| i + before[i..].chars().next().map_or(1, char::len_utf8))
        .unwrap_or(0);
    before[start..].to_string()
}

pub fn utf16_col_to_byte_idx(line: &str, col_utf16: usize) -> usize {
    let mut acc = 0usize;
    for (byte_idx, ch) in line.char_indices() {
        if acc >= col_utf16 {
            return byte_idx;
        }
        acc += ch.len_utf16();
    }
    line.len()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TerminalPoint {
    /// Scrollback-anchored logical row (`scrollback_len - scrollback_offset + vis_row`).
    pub row: usize,
    /// Column boundary in `0..=cols` (half-open selection endpoint).
    pub col: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalSelectionMode {
    Char,
    Word,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSelection {
    pub anchor: TerminalPoint,
    pub focus: TerminalPoint,
    /// Original click/word/line span used to extend cleanly in either direction while dragging.
    pub origin_start: TerminalPoint,
    pub origin_end: TerminalPoint,
    pub mode: TerminalSelectionMode,
}

impl TerminalSelection {
    pub fn ordered(self) -> (TerminalPoint, TerminalPoint) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.focus
    }
}

pub struct TerminalTab {
    pub id: u64,
    pub title: String,
    pub parser: vt100::Parser,
    pub writer: PtyWriter,
    pub cols: u16,
    pub rows: u16,
    pub exited: bool,
    pub exit_code: Option<u32>,
    pub scrollback_offset: usize,
    pub render_revision: u64,
    /// Opaque frontend-owned render cache slot (downcast by the active UI backend).
    pub render_cache: Option<Box<dyn std::any::Any + Send>>,
    pub initial_resize_sent: bool,
    pub pending_remote_resize: Option<(u16, u16)>,
    pub last_resize_at: Option<Instant>,
    pub selection: Option<TerminalSelection>,
    pub selecting: bool,
    pub last_click_at: Option<Instant>,
    pub last_click_cell: Option<(usize, u16)>,
    pub click_streak: u8,
}

impl TerminalTab {
    pub fn new(id: u64, title: String, writer: PtyWriter, cols: u16, rows: u16) -> Self {
        let nz_rows = NonZeroU16::new(rows.max(2)).unwrap();
        let nz_cols = NonZeroU16::new(cols.max(10)).unwrap();
        Self {
            id,
            title,
            parser: vt100::Parser::new(nz_rows, nz_cols, 2000),
            writer,
            cols: nz_cols.get(),
            rows: nz_rows.get(),
            exited: false,
            exit_code: None,
            scrollback_offset: 0,
            render_revision: 1,
            render_cache: None,
            initial_resize_sent: false,
            pending_remote_resize: None,
            last_resize_at: None,
            selection: None,
            selecting: false,
            last_click_at: None,
            last_click_cell: None,
            click_streak: 0,
        }
    }

    pub fn process_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.parser.process(bytes);
        self.render_revision = self.render_revision.wrapping_add(1);
    }
}

#[derive(Default)]
pub struct FileTreeState {
    pub root_dir: String,
    pub root_input: String,
    pub expanded: HashSet<String>,
    pub loading: HashSet<String>,
    pub loading_files: HashSet<String>,
    pub children: HashMap<String, Vec<RemoteEntry>>,
    pub selected_path: Option<String>,
    pub pending_dialog: Option<FsDialogState>,
}

pub enum FsDialogState {
    NewFile { parent_dir: String, name: String },
    NewDir { parent_dir: String, name: String },
    Rename { old_path: String, new_name: String },
    ConfirmDelete { entry: RemoteEntry },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectMode {
    #[default]
    DirectSsh,
    RelayTunnel,
}

pub struct ConnectModalState {
    pub open: bool,
    pub mode: ConnectMode,
    pub form: HostProfile,
    pub auth_is_password: bool,
    pub password_buf: String,
    pub passphrase_buf: String,
    pub connecting: bool,
    pub error: Option<String>,
    pub pending_host_key: Option<HostKeyPrompt>,
    // Relay Tunnel fields
    pub relay_url: String,
    pub relay_token: String,
    pub remember_relay_token: bool,
    pub relay_override_root: String,
    pub relay_machines: Vec<MachineInfo>,
    pub fetching_machines: bool,
    pub relay_error: Option<String>,
}

impl Default for ConnectModalState {
    fn default() -> Self {
        let form = HostProfile::default();
        let auth_is_password = matches!(form.auth, yare_remote::AuthConfig::AskPassword);
        Self {
            // Start directly in the editor workbench (usable offline as a local text editor).
            open: false,
            mode: ConnectMode::DirectSsh,
            form,
            auth_is_password,
            password_buf: String::new(),
            passphrase_buf: String::new(),
            connecting: false,
            error: None,
            pending_host_key: None,
            relay_url: String::new(),
            relay_token: String::new(),
            remember_relay_token: false,
            relay_override_root: String::new(),
            relay_machines: Vec::new(),
            fetching_machines: false,
            relay_error: None,
        }
    }
}

#[derive(Default)]
pub struct FindBarState {
    pub open: bool,
    pub show_replace: bool,
    pub query: String,
    pub replace_with: String,
    pub options: SearchOptions,
    pub last_state: Option<SearchState>,
    pub request_focus: bool,
}

#[derive(Default)]
pub struct QuickRunState {
    pub open: bool,
    pub custom_command: String,
    pub request_focus: bool,
}

pub struct UnsavedClosePrompt {
    pub tab_index: usize,
    pub title: String,
    pub is_remote: bool,
}

pub struct ToastMessage {
    pub text: String,
    pub is_error: bool,
    pub created_at: Instant,
}
