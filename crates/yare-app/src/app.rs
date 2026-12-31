use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, Id, Key, RichText, Window};
use sweeteditor::{
    AutoIndentMode, CurrentLineRenderMode, Document, Editor, EditorOptions, FoldArrowMode,
    ScrollbarConfig, SpanLayer, WrapMode,
};
use tokio::runtime::Runtime;
use tokio::sync::mpsc;
use yare_remote::{
    ConnectCredentials, ConnectionInfo, EntryKind, HostKeyVerifier, HostProfile, MachineInfo,
    PtyEvent, RelayBackend, RemoteBackend, RemoteEntry, SshBackend, YareConfig,
    list_online_machines, load_config, load_ssh_config_hosts, parent_remote_path,
    remote_file_name, save_config,
};
use yare_syntax::{LanguageId, SyntaxEngine, dark_syntax_styles};

use crate::state::{
    AppEvent, ConnectModalState, EditorTab, FileTreeState, FindBarState, MAX_DIRECT_OPEN_BYTES,
    QuickRunState, TerminalTab, ToastMessage, UnsavedClosePrompt,
};
use crate::ui::connect_modal::{ConnectModalAction, show_connect_modal};
use crate::ui::editor_view::{EguiTextMeasurer, show_editor_view};
use crate::ui::file_tree::{FileTreeAction, show_file_tree};
use crate::ui::quick_run::{QuickRunAction, show_quick_run_modal};
use crate::ui::tab_bar::{TabBarAction, show_tab_bar};
use crate::ui::terminal_panel::{TerminalPanelAction, show_terminal_panel};
use crate::ui::theme;
use crate::ui::top_bar::{TopBarAction, show_top_bar};

pub struct YareApp {
    rt: Runtime,
    egui_ctx: egui::Context,
    event_tx: mpsc::UnboundedSender<AppEvent>,
    event_rx: mpsc::UnboundedReceiver<AppEvent>,

    config: YareConfig,
    ssh_config_hosts: Vec<HostProfile>,
    backend: Option<Arc<dyn RemoteBackend>>,
    connection_info: Option<ConnectionInfo>,

    syntax: SyntaxEngine,
    file_tree: FileTreeState,
    tabs: Vec<EditorTab>,
    active_tab: Option<usize>,
    terminals: Vec<TerminalTab>,
    active_terminal: Option<usize>,
    next_terminal_id: u64,

    sidebar_visible: bool,
    terminal_visible: bool,
    connect_modal: ConnectModalState,
    find_bar: FindBarState,
    quick_run: QuickRunState,
    unsaved_prompt: Option<UnsavedClosePrompt>,
    toast: Option<ToastMessage>,

    editor_focus_id: Id,
    terminal_focus_id: Id,
    pending_editor_focus: bool,
    pending_terminal_focus: bool,
}

impl YareApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::fonts::configure_fonts(&cc.egui_ctx);
        theme::apply_egui_theme(&cc.egui_ctx);

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("yare-remote-io")
            .enable_all()
            .build()
            .expect("failed to initialize Tokio runtime");
        let (event_tx, event_rx) = mpsc::unbounded_channel();

        let config = load_config();
        let ssh_config_hosts = load_ssh_config_hosts();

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
            connect_modal.mode = crate::state::ConnectMode::RelayTunnel;
        }

        Self {
            rt,
            egui_ctx: cc.egui_ctx.clone(),
            event_tx,
            event_rx,
            config,
            ssh_config_hosts,
            backend: None,
            connection_info: None,
            syntax: SyntaxEngine::new(),
            file_tree: FileTreeState::default(),
            tabs: Vec::new(),
            active_tab: None,
            terminals: Vec::new(),
            active_terminal: None,
            next_terminal_id: 1,
            sidebar_visible: true,
            terminal_visible: true,
            connect_modal,
            find_bar: FindBarState::default(),
            quick_run: QuickRunState::default(),
            unsaved_prompt: None,
            toast: None,
            editor_focus_id: Id::unique("yare_sweeteditor_canvas"),
            terminal_focus_id: Id::unique("yare_remote_terminal_canvas"),
            pending_editor_focus: false,
            pending_terminal_focus: false,
        }
    }

    fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.toast = Some(ToastMessage {
            text: text.into(),
            is_error,
            created_at: Instant::now(),
        });
    }

    fn start_connect(&mut self, profile: HostProfile, credentials: ConnectCredentials) {
        self.connect_modal.connecting = true;
        self.connect_modal.error = None;

        let tx = self.event_tx.clone();
        let ctx = self.egui_ctx.clone();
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

    fn fetch_relay_machines(&mut self, relay_url: String, token: String, remember_token: bool) {
        self.connect_modal.fetching_machines = true;
        self.connect_modal.relay_error = None;
        self.persist_relay_prefs(&relay_url, &token, remember_token, None);

        let tx = self.event_tx.clone();
        let ctx = self.egui_ctx.clone();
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

    fn start_connect_relay(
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
        let ctx = self.egui_ctx.clone();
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

    fn persist_relay_prefs(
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

    fn disconnect(&mut self) {
        for term in &self.terminals {
            term.writer.close();
        }
        self.terminals.clear();
        self.active_terminal = None;
        self.tabs.clear();
        self.active_tab = None;
        self.file_tree = FileTreeState::default();
        self.connection_info = None;

        if let Some(backend) = self.backend.take() {
            let tx = self.event_tx.clone();
            let ctx = self.egui_ctx.clone();
            self.rt.spawn(async move {
                let _ = backend.disconnect().await;
                let _ = tx.send(AppEvent::Disconnected);
                ctx.request_repaint();
            });
        }
    }

    fn request_list_dir(&mut self, path: String) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        self.file_tree.loading.insert(path.clone());
        let tx = self.event_tx.clone();
        let ctx = self.egui_ctx.clone();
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

    fn request_open_file(&mut self, entry: RemoteEntry) {
        if let Some(existing_idx) = self.tabs.iter().position(|t| t.path == entry.path) {
            self.active_tab = Some(existing_idx);
            self.pending_editor_focus = true;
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
        let tx = self.event_tx.clone();
        let ctx = self.egui_ctx.clone();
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

    fn request_save_tab(&mut self, tab_idx: usize) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return;
        };
        let Some(doc) = tab.editor.document() else {
            return;
        };
        let content = doc.text_utf8().into_bytes();
        let path = tab.path.clone();
        tab.saving = true;

        let tx = self.event_tx.clone();
        let ctx = self.egui_ctx.clone();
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

    fn spawn_terminal(&mut self, cwd: Option<String>, initial_command: Option<String>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let id = self.next_terminal_id;
        self.next_terminal_id += 1;
        let title = format!("Shell #{id}");
        self.terminal_visible = true;

        let tx = self.event_tx.clone();
        let ctx = self.egui_ctx.clone();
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

    fn run_command_in_terminal(&mut self, cmd: String) {
        self.terminal_visible = true;
        if let Some(active_idx) = self.active_terminal
            && let Some(term) = self.terminals.get_mut(active_idx)
            && !term.exited
        {
            let line = format!("{cmd}\r");
            let _ = term.writer.write_bytes(line.into_bytes());
            self.pending_terminal_focus = true;
            self.egui_ctx.request_repaint();
            return;
        }
        // No running terminal yet: open one in remote project root and execute command immediately.
        let root = if self.file_tree.root_dir.is_empty() {
            None
        } else {
            Some(self.file_tree.root_dir.clone())
        };
        self.spawn_terminal(root, Some(cmd));
    }

    fn create_editor_tab(&mut self, path: String, content: String) {
        let mut measurer = EguiTextMeasurer::new(&self.egui_ctx, self.config.editor.font_size);
        let mut editor = Editor::new(&EditorOptions::default(), &mut measurer);
        let _ = editor.set_render_colors(&theme::editor_render_colors());
        let _ = editor.set_range_effect_styles(&theme::editor_range_effect_styles());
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
        let _ = editor.set_wrap_mode(if self.config.editor.wrap_lines {
            WrapMode::WordBreak
        } else {
            WrapMode::None
        }, &mut measurer);
        let _ = editor.set_scrollbar_config(&ScrollbarConfig::default());
        let _ = editor.register_batch_text_styles(&dark_syntax_styles());

        let doc = Document::from_utf8(&content);
        let _ = editor.set_document(doc, &mut measurer);

        let language = LanguageId::from_path(&path);
        if let Some(lang) = language {
            let spans = self.syntax.highlight(lang, &content);
            if !spans.is_empty() {
                let _ = editor.set_batch_line_spans(SpanLayer::Syntax, &spans);
            }
        }

        let title = remote_file_name(&path).to_string();
        self.tabs.push(EditorTab {
            path,
            title,
            language,
            editor,
            render_model: None,
            dirty: false,
            saving: false,
            needs_highlight: false,
            last_edit_at: None,
            last_viewport: (0, 0),
            ime_preedit: String::new(),
            cursor_blink_epoch: Instant::now(),
        });
        self.active_tab = Some(self.tabs.len() - 1);
        self.pending_editor_focus = true;
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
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
                    self.connect_modal.connecting = false;
                    self.connect_modal.open = false;
                    self.connect_modal.error = None;
                    self.connect_modal.relay_error = None;
                    self.connect_modal.password_buf.clear();
                    self.connect_modal.passphrase_buf.clear();

                    self.file_tree = FileTreeState {
                        root_dir: root.clone(),
                        root_input: root.clone(),
                        ..Default::default()
                    };
                    self.file_tree.expanded.insert(root.clone());
                    self.file_tree.children.insert(root.clone(), root_entries);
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
                    self.file_tree.loading.remove(&path);
                    self.file_tree.children.insert(path, entries);
                }
                AppEvent::DirListFailed { path, error } => {
                    self.file_tree.loading.remove(&path);
                    self.show_toast(format!("Failed to list `{path}`: {error}"), true);
                }
                AppEvent::FileLoaded { path, content } => {
                    self.create_editor_tab(path, content);
                }
                AppEvent::FileLoadFailed { path, error } => {
                    self.show_toast(format!("Failed to open `{path}`: {error}"), true);
                }
                AppEvent::FileSaved { path } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.path == path) {
                        tab.dirty = false;
                        tab.saving = false;
                    }
                    self.show_toast(format!("Saved {path}"), false);
                }
                AppEvent::FileSaveFailed { path, error } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.path == path) {
                        tab.saving = false;
                    }
                    self.show_toast(format!("Save failed (`{path}`): {error}"), true);
                }
                AppEvent::FsMutationDone {
                    parent_dir,
                    message,
                } => {
                    self.show_toast(message, false);
                    self.request_list_dir(parent_dir);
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
                        term.parser.process(&bytes);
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
            }
        }
    }

    fn refresh_debounced_syntax(&mut self) {
        for tab in &mut self.tabs {
            if !tab.needs_highlight {
                continue;
            }
            let ready = tab
                .last_edit_at
                .map(|t| t.elapsed() >= Duration::from_millis(120))
                .unwrap_or(true);
            if !ready {
                self.egui_ctx
                    .request_repaint_after(Duration::from_millis(130));
                continue;
            }
            tab.needs_highlight = false;
            if let Some(lang) = tab.language
                && let Some(doc) = tab.editor.document()
            {
                let text = doc.text_utf8();
                let spans = self.syntax.highlight(lang, &text);
                let _ = tab.editor.clear_highlights_layer(SpanLayer::Syntax);
                if !spans.is_empty() {
                    let _ = tab.editor.set_batch_line_spans(SpanLayer::Syntax, &spans);
                }
                tab.render_model = None;
            }
        }
    }

    fn adjust_font_size(&mut self, delta: f32) {
        let next = (self.config.editor.font_size + delta).clamp(10.0, 28.0);
        if (next - self.config.editor.font_size).abs() > 0.05 {
            self.config.editor.font_size = next;
            let mut measurer = EguiTextMeasurer::new(&self.egui_ctx, next);
            for tab in &mut self.tabs {
                let _ = tab.editor.on_font_metrics_changed(&mut measurer);
                tab.render_model = None;
            }
            let _ = save_config(&self.config);
        }
    }

    fn close_tab_immediate(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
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

    fn handle_file_tree_action(&mut self, action: FileTreeAction) {
        match action {
            FileTreeAction::ChangeRoot(new_root) => {
                self.file_tree.root_dir = new_root.clone();
                self.file_tree.root_input = new_root.clone();
                self.file_tree.expanded.clear();
                self.file_tree.expanded.insert(new_root.clone());
                self.request_list_dir(new_root);
            }
            FileTreeAction::RefreshDir(dir) | FileTreeAction::ExpandDir(dir) => {
                self.request_list_dir(dir);
            }
            FileTreeAction::OpenFile(entry) => {
                self.request_open_file(entry);
            }
            FileTreeAction::OpenTerminalInDir(dir) => {
                self.spawn_terminal(Some(dir), None);
            }
            FileTreeAction::CreateFile { parent_dir, path } => {
                let Some(backend) = self.backend.clone() else {
                    return;
                };
                let tx = self.event_tx.clone();
                let ctx = self.egui_ctx.clone();
                self.rt.spawn(async move {
                    match backend.create_file(&path).await {
                        Ok(()) => {
                            let _ = tx.send(AppEvent::FsMutationDone {
                                parent_dir,
                                message: format!("Created file {path}"),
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
            FileTreeAction::CreateDir { parent_dir, path } => {
                let Some(backend) = self.backend.clone() else {
                    return;
                };
                let tx = self.event_tx.clone();
                let ctx = self.egui_ctx.clone();
                self.rt.spawn(async move {
                    match backend.create_dir(&path).await {
                        Ok(()) => {
                            let _ = tx.send(AppEvent::FsMutationDone {
                                parent_dir,
                                message: format!("Created directory {path}"),
                            });
                        }
                        Err(err) => {
                            let _ = tx.send(AppEvent::FsMutationFailed(format!("{err:#}")));
                        }
                    }
                    ctx.request_repaint();
                });
            }
            FileTreeAction::Rename { old_path, new_path } => {
                let Some(backend) = self.backend.clone() else {
                    return;
                };
                let parent_dir = parent_remote_path(&old_path);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.path == old_path) {
                    tab.path = new_path.clone();
                    tab.title = remote_file_name(&new_path).to_string();
                    tab.language = LanguageId::from_path(&new_path);
                    tab.needs_highlight = true;
                }
                let tx = self.event_tx.clone();
                let ctx = self.egui_ctx.clone();
                self.rt.spawn(async move {
                    match backend.rename(&old_path, &new_path).await {
                        Ok(()) => {
                            let _ = tx.send(AppEvent::FsMutationDone {
                                parent_dir,
                                message: format!("Renamed to {new_path}"),
                            });
                        }
                        Err(err) => {
                            let _ = tx.send(AppEvent::FsMutationFailed(format!("{err:#}")));
                        }
                    }
                    ctx.request_repaint();
                });
            }
            FileTreeAction::Delete(entry) => {
                let Some(backend) = self.backend.clone() else {
                    return;
                };
                let parent_dir = parent_remote_path(&entry.path);
                let tx = self.event_tx.clone();
                let ctx = self.egui_ctx.clone();
                self.rt.spawn(async move {
                    let res = if entry.kind == EntryKind::Directory {
                        backend.remove_dir(&entry.path).await
                    } else {
                        backend.remove_file(&entry.path).await
                    };
                    match res {
                        Ok(()) => {
                            let _ = tx.send(AppEvent::FsMutationDone {
                                parent_dir,
                                message: format!("Deleted {}", entry.path),
                            });
                        }
                        Err(err) => {
                            let _ = tx.send(AppEvent::FsMutationFailed(format!("{err:#}")));
                        }
                    }
                    ctx.request_repaint();
                });
            }
        }
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let (f5, ctrl_shift_r, ctrl_backtick, ctrl_w) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            (
                i.key_pressed(Key::F5),
                ctrl && i.modifiers.shift && i.key_pressed(Key::R),
                ctrl && i.key_pressed(Key::Backtick),
                ctrl && i.key_pressed(Key::W),
            )
        });

        if (f5 || ctrl_shift_r) && self.connection_info.is_some() {
            self.quick_run.open = true;
            self.quick_run.request_focus = true;
        }
        if ctrl_backtick {
            self.terminal_visible = !self.terminal_visible;
        }
        if ctrl_w
            && let Some(idx) = self.active_tab
        {
            if self.tabs.get(idx).is_some_and(|t| t.dirty) {
                self.unsaved_prompt = Some(UnsavedClosePrompt {
                    tab_index: idx,
                    path: self.tabs[idx].path.clone(),
                });
            } else {
                self.close_tab_immediate(idx);
            }
        }
    }

    fn show_unsaved_close_dialog(&mut self, ctx: &egui::Context) {
        let Some(prompt) = self.unsaved_prompt.take() else {
            return;
        };
        let mut keep = true;
        Window::new("Unsaved Changes")
            .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("Save changes to `{}` on remote host before closing?", prompt.path));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save & Close").clicked() {
                        self.request_save_tab(prompt.tab_index);
                        self.close_tab_immediate(prompt.tab_index);
                        keep = false;
                    }
                    if ui
                        .button(RichText::new("Discard").color(theme::ACCENT_RED))
                        .clicked()
                    {
                        self.close_tab_immediate(prompt.tab_index);
                        keep = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            });
        if keep {
            self.unsaved_prompt = Some(prompt);
        }
    }
}

impl eframe::App for YareApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events();
        self.refresh_debounced_syntax();
        self.handle_global_shortcuts(&ctx);

        // Expire transient toast after 4 seconds
        if let Some(t) = &self.toast
            && t.created_at.elapsed() >= Duration::from_secs(4)
        {
            self.toast = None;
        }

        // Top Bar
        egui::Panel::top("yare_top_bar")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                let active_tab_ref = self.active_tab.and_then(|i| self.tabs.get(i));
                if let Some(act) = show_top_bar(
                    ui,
                    self.connection_info.as_ref(),
                    self.connect_modal.connecting,
                    active_tab_ref.is_some_and(|t| t.dirty),
                    active_tab_ref.is_some(),
                    self.sidebar_visible,
                    self.terminal_visible,
                    self.config.editor.font_size,
                ) {
                    match act {
                        TopBarAction::OpenConnectModal => self.connect_modal.open = true,
                        TopBarAction::Disconnect => self.disconnect(),
                        TopBarAction::SaveActiveTab => {
                            if let Some(idx) = self.active_tab {
                                self.request_save_tab(idx);
                            }
                        }
                        TopBarAction::OpenQuickRun => {
                            self.quick_run.open = true;
                            self.quick_run.request_focus = true;
                        }
                        TopBarAction::ToggleTerminal => {
                            self.terminal_visible = !self.terminal_visible;
                        }
                        TopBarAction::OpenNewTerminal => {
                            let cwd = if self.file_tree.root_dir.is_empty() {
                                None
                            } else {
                                Some(self.file_tree.root_dir.clone())
                            };
                            self.spawn_terminal(cwd, None);
                        }
                        TopBarAction::ToggleSidebar => {
                            self.sidebar_visible = !self.sidebar_visible;
                        }
                        TopBarAction::ToggleFind => {
                            self.find_bar.open = !self.find_bar.open;
                            self.find_bar.request_focus = self.find_bar.open;
                        }
                        TopBarAction::ZoomIn => self.adjust_font_size(1.0),
                        TopBarAction::ZoomOut => self.adjust_font_size(-1.0),
                    }
                }
            });

        // Bottom Status Bar
        egui::Panel::bottom("yare_status_bar")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 3))
                    .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(toast) = &self.toast {
                        let color = if toast.is_error {
                            theme::ACCENT_RED
                        } else {
                            theme::ACCENT_GREEN
                        };
                        ui.label(RichText::new(&toast.text).size(11.5).color(color));
                    } else {
                        ui.label(
                            RichText::new("Zero-Local-Cache Mode: code & builds stay on remote host")
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(tab) = self.active_tab.and_then(|i| self.tabs.get(i)) {
                            let pos = tab.editor.cursor_position();
                            let lang_name = tab
                                .language
                                .map(|l| l.display_name())
                                .unwrap_or("Plain Text");
                            ui.label(
                                RichText::new(format!(
                                    "Ln {}, Col {}   |   {}   |   UTF-8   |   SweetEditor",
                                    pos.line + 1,
                                    pos.column + 1,
                                    lang_name
                                ))
                                .size(11.5)
                                .color(theme::TEXT_SECONDARY),
                            );
                        } else {
                            ui.label(
                                RichText::new("SweetEditor C++17 Core")
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        }
                    });
                });
            });

        // Left Sidebar: Remote File Explorer
        if self.sidebar_visible {
            egui::Panel::left("yare_file_explorer")
                .resizable(true)
                .default_size(260.0)
                .size_range(170.0..=520.0)
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG_SIDEBAR)
                        .inner_margin(egui::Margin::same(8))
                        .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE)),
                )
                .show(ui, |ui| {
                    if let Some(act) = show_file_tree(
                        ui,
                        &mut self.file_tree,
                        self.connection_info.is_some(),
                    ) {
                        self.handle_file_tree_action(act);
                    }
                });
        }

        // Bottom Collapsible Panel: Integrated Remote PTY Terminal
        if self.terminal_visible {
            egui::Panel::bottom("yare_terminal_panel")
                .resizable(true)
                .default_size(220.0)
                .size_range(110.0..=520.0)
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG_SIDEBAR)
                        .inner_margin(egui::Margin::same(6))
                        .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE)),
                )
                .show(ui, |ui| {
                    let request_terminal_focus = self.active_terminal.is_some()
                        && std::mem::take(&mut self.pending_terminal_focus);
                    if let Some(act) = show_terminal_panel(
                        ui,
                        &mut self.terminals,
                        self.active_terminal,
                        self.connection_info.is_some(),
                        self.terminal_focus_id,
                        request_terminal_focus,
                    ) {
                        match act {
                            TerminalPanelAction::NewTerminal => {
                                let cwd = if self.file_tree.root_dir.is_empty() {
                                    None
                                } else {
                                    Some(self.file_tree.root_dir.clone())
                                };
                                self.spawn_terminal(cwd, None);
                            }
                            TerminalPanelAction::SelectTerminal(idx) => {
                                self.active_terminal = Some(idx);
                                self.pending_terminal_focus = true;
                                ctx.request_repaint();
                            }
                            TerminalPanelAction::CloseTerminal(idx) => {
                                if idx < self.terminals.len() {
                                    self.terminals[idx].writer.close();
                                    self.terminals.remove(idx);
                                    if self.terminals.is_empty() {
                                        self.active_terminal = None;
                                    } else {
                                        self.active_terminal = Some(idx.min(self.terminals.len() - 1));
                                    }
                                }
                            }
                            TerminalPanelAction::HidePanel => {
                                self.terminal_visible = false;
                            }
                        }
                    }
                });
        }

        // Central Panel: Tab Bar + SweetEditor Canvas (or Welcome Screen)
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG_EDITOR))
            .show(ui, |ui| {
                if let Some(tab_action) = show_tab_bar(ui, &self.tabs, self.active_tab) {
                    match tab_action {
                        TabBarAction::Select(idx) => {
                            self.active_tab = Some(idx);
                            self.pending_editor_focus = true;
                        }
                        TabBarAction::Close(idx) => {
                            if self.tabs.get(idx).is_some_and(|t| t.dirty) {
                                self.unsaved_prompt = Some(UnsavedClosePrompt {
                                    tab_index: idx,
                                    path: self.tabs[idx].path.clone(),
                                });
                            } else {
                                self.close_tab_immediate(idx);
                            }
                        }
                    }
                }

                if let Some(active_idx) = self.active_tab.filter(|&i| i < self.tabs.len()) {
                    let font_size = self.config.editor.font_size;
                    let request_editor_focus = std::mem::take(&mut self.pending_editor_focus);
                    let ev_out = show_editor_view(
                        ui,
                        &mut self.tabs[active_idx],
                        &mut self.find_bar,
                        font_size,
                        self.editor_focus_id,
                        request_editor_focus,
                    );
                    if ev_out.save_requested {
                        self.request_save_tab(active_idx);
                    }
                    if ev_out.open_find {
                        self.find_bar.open = true;
                        self.find_bar.show_replace = false;
                        self.find_bar.request_focus = true;
                    }
                    if ev_out.open_replace {
                        self.find_bar.open = true;
                        self.find_bar.show_replace = true;
                        self.find_bar.request_focus = true;
                    }
                    if ev_out.zoom_delta.abs() > 0.01 {
                        self.adjust_font_size(ev_out.zoom_delta);
                    }
                } else {
                    self.show_welcome_screen(ui);
                }
            });

        // Modals
        if let Some(act) = show_connect_modal(
            &ctx,
            &mut self.connect_modal,
            &self.config.hosts,
            &self.ssh_config_hosts,
        ) {
            match act {
                ConnectModalAction::ConnectSsh {
                    profile,
                    credentials,
                } => {
                    self.start_connect(profile, credentials);
                }
                ConnectModalAction::FetchRelayMachines {
                    relay_url,
                    token,
                    remember_token,
                } => {
                    self.fetch_relay_machines(relay_url, token, remember_token);
                }
                ConnectModalAction::ConnectRelay {
                    relay_url,
                    token,
                    remember_token,
                    machine,
                    override_root,
                } => {
                    self.start_connect_relay(
                        relay_url,
                        token,
                        remember_token,
                        machine,
                        override_root,
                    );
                }
                ConnectModalAction::SaveProfile(profile) => {
                    if let Some(existing) = self
                        .config
                        .hosts
                        .iter_mut()
                        .find(|h| h.display_label() == profile.display_label())
                    {
                        *existing = profile;
                    } else {
                        self.config.hosts.push(profile);
                    }
                    match save_config(&self.config) {
                        Ok(()) => self.show_toast("Host profile saved to config.toml", false),
                        Err(e) => self.show_toast(format!("Failed to save config: {e}"), true),
                    }
                }
                ConnectModalAction::DeleteSavedProfile(idx) => {
                    if idx < self.config.hosts.len() {
                        self.config.hosts.remove(idx);
                        let _ = save_config(&self.config);
                    }
                }
                ConnectModalAction::ReloadSshConfig => {
                    self.ssh_config_hosts = load_ssh_config_hosts();
                    self.show_toast(
                        format!(
                            "Loaded {} host(s) from ~/.ssh/config",
                            self.ssh_config_hosts.len()
                        ),
                        false,
                    );
                }
            }
        }

        let active_file = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.path.clone());
        let root_dir = self.file_tree.root_dir.clone();
        if let Some(QuickRunAction::RunCommand(cmd)) = show_quick_run_modal(
            &ctx,
            &mut self.quick_run,
            &self.config.quick_run,
            active_file.as_deref(),
            &root_dir,
        ) {
            self.run_command_in_terminal(cmd);
        }

        self.show_unsaved_close_dialog(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.disconnect();
    }
}

impl YareApp {
    fn show_welcome_screen(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.25);
            ui.label(
                RichText::new("yare")
                    .size(40.0)
                    .strong()
                    .color(theme::ACCENT_BLUE),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("Remote-First Native Code Editor  ·  Rust + SweetEditor")
                    .size(14.5)
                    .color(theme::TEXT_SECONDARY),
            );
            ui.add_space(18.0);
            if self.connection_info.is_none() {
                if ui
                    .add_sized(
                        egui::vec2(210.0, 36.0),
                        egui::Button::new(
                            RichText::new("Connect to Remote Host")
                                .size(14.0)
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(0x36, 0x52, 0x8F)),
                    )
                    .clicked()
                {
                    self.connect_modal.open = true;
                }
            } else {
                ui.label(
                    RichText::new("Select any file from the left Remote Explorer to edit in RAM.")
                        .size(13.5)
                        .color(theme::TEXT_SECONDARY),
                );
            }
            ui.add_space(20.0);
            ui.label(
                RichText::new(
                    "Ctrl+S Save   ·   Ctrl+F Find   ·   F5 / Ctrl+Shift+R Quick Run   ·   Ctrl+` Terminal",
                )
                .size(12.0)
                .color(theme::TEXT_MUTED),
            );
        });
    }
}
