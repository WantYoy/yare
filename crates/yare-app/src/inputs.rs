use std::path::PathBuf;
use std::time::Instant;

use gpui::{App, Context, Entity, Subscription, Window, prelude::*};
use gpui_component::input::{InputEvent, InputState};
use yare_remote::{AuthConfig, join_remote_path, parent_remote_path, save_config};
use yare_workbench::actions::{FileTreeAction, PluginsPanelAction};
use yare_workbench::local_fs::{join_local_path, parent_local_path};
use yare_workbench::state::{DialogKind, ExplorerMode, FsDialogState};

use crate::model::WorkbenchModel;

/// Central registry of all native `gpui-component` single-line [`InputState`] entities across the
/// workbench, keeping every text box synchronized with [`WorkbenchModel`] and supporting full
/// native cursor, selection, clipboard, password masking, and CJK IME composition.
pub struct InputRegistry {
    // Find / Replace bar
    pub find_query: Entity<InputState>,
    pub find_replace: Entity<InputState>,
    // File explorer & FS dialogs
    pub explorer_root: Entity<InputState>,
    pub fs_dialog_input: Entity<InputState>,
    // Plugins sidebar
    pub plugins_search: Entity<InputState>,
    pub openvsx_query: Entity<InputState>,
    pub custom_plugin_id: Entity<InputState>,
    pub custom_plugin_name: Entity<InputState>,
    pub custom_plugin_lang: Entity<InputState>,
    pub custom_plugin_exts: Entity<InputState>,
    pub custom_plugin_cmd: Entity<InputState>,
    pub custom_plugin_args: Entity<InputState>,
    pub inline_lsp_cmd: Entity<InputState>,
    pub inline_lsp_args: Entity<InputState>,
    pub inline_lsp_triggers: Entity<InputState>,
    // Extension detail LSP & Remote tab
    pub ext_lsp_cmd: Entity<InputState>,
    pub ext_lsp_args: Entity<InputState>,
    pub ext_lsp_langs: Entity<InputState>,
    pub ext_lsp_triggers: Entity<InputState>,
    pub ext_lsp_install_cmd: Entity<InputState>,
    pub ext_lsp_target_ver: Entity<InputState>,
    // Connect modal (SSH + Relay)
    pub ssh_alias: Entity<InputState>,
    pub ssh_host: Entity<InputState>,
    pub ssh_port: Entity<InputState>,
    pub ssh_user: Entity<InputState>,
    pub ssh_dir: Entity<InputState>,
    pub ssh_key_file: Entity<InputState>,
    pub ssh_password: Entity<InputState>,
    pub ssh_passphrase: Entity<InputState>,
    pub relay_url: Entity<InputState>,
    pub relay_token: Entity<InputState>,
    pub relay_dir: Entity<InputState>,
    // Quick Run, LSP modals, Path Prompt, Settings
    pub quick_run_cmd: Entity<InputState>,
    pub rename_symbol: Entity<InputState>,
    pub symbol_outline_query: Entity<InputState>,
    pub workspace_symbol_query: Entity<InputState>,
    pub path_prompt: Entity<InputState>,
    pub settings_openvsx_url: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

fn new_input(
    placeholder: &'static str,
    masked: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(placeholder);
        if masked {
            s = s.masked(true);
        }
        s
    })
}

pub fn sync_input_value(
    input: &Entity<InputState>,
    desired: &str,
    window: &mut Window,
    cx: &mut App,
) {
    if input.read(cx).value().as_ref() != desired {
        let val = desired.to_string();
        input.update(cx, |state, cx| state.set_value(val, window, cx));
    }
}

impl InputRegistry {
    pub fn new<V: 'static>(
        model: Entity<WorkbenchModel>,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let find_query = new_input("Search pattern...", false, window, cx);
        let find_replace = new_input("Replacement text...", false, window, cx);
        let explorer_root = new_input("Directory path...", false, window, cx);
        let fs_dialog_input = new_input("Name...", false, window, cx);

        let plugins_search = new_input("Filter installed extensions...", false, window, cx);
        let openvsx_query = new_input("Search OpenVSX (.vsix)...", false, window, cx);
        let custom_plugin_id = new_input("my-lang-lsp", false, window, cx);
        let custom_plugin_name = new_input("My Language Server", false, window, cx);
        let custom_plugin_lang = new_input("lang", false, window, cx);
        let custom_plugin_exts = new_input("ext1, ext2", false, window, cx);
        let custom_plugin_cmd = new_input("language-server", false, window, cx);
        let custom_plugin_args = new_input("--stdio", false, window, cx);
        let inline_lsp_cmd = new_input("e.g. rust-analyzer / clangd / gopls", false, window, cx);
        let inline_lsp_args = new_input("e.g. --stdio", false, window, cx);
        let inline_lsp_triggers = new_input("e.g. . : >", false, window, cx);

        let ext_lsp_cmd = new_input(
            "e.g. rust-analyzer / clangd / gopls / basedpyright-langserver",
            false,
            window,
            cx,
        );
        let ext_lsp_args = new_input("e.g. --stdio", false, window, cx);
        let ext_lsp_langs = new_input("e.g. rust (comma-separated)", false, window, cx);
        let ext_lsp_triggers = new_input("e.g. . : >", false, window, cx);
        let ext_lsp_install_cmd = new_input("Optional custom install override", false, window, cx);
        let ext_lsp_target_ver = new_input("latest (or e.g. v0.16.2)", false, window, cx);

        let ssh_alias = new_input("e.g. prod-devbox", false, window, cx);
        let ssh_host = new_input("IP or hostname", false, window, cx);
        let ssh_port = new_input("22", false, window, cx);
        let ssh_user = new_input("ubuntu / root", false, window, cx);
        let ssh_dir = new_input("optional (default: $HOME)", false, window, cx);
        let ssh_key_file = new_input("~/.ssh/id_ed25519", false, window, cx);
        let ssh_password = new_input("memory-only, never saved", true, window, cx);
        let ssh_passphrase = new_input("optional (memory-only)", true, window, cx);
        let relay_url = new_input("ws://host/yare-relay", false, window, cx);
        let relay_token = new_input("YARE_RELAY_TOKEN", true, window, cx);
        let relay_dir = new_input("optional (default: agent --root / $HOME)", false, window, cx);

        let quick_run_cmd = new_input(
            "Enter remote command... (supports {file}, {dir}, {root})",
            false,
            window,
            cx,
        );
        let rename_symbol = new_input("New symbol name...", false, window, cx);
        let symbol_outline_query = new_input("Type symbol name to filter...", false, window, cx);
        let workspace_symbol_query = new_input(
            "Search functions, structs, classes across workspace...",
            false,
            window,
            cx,
        );
        let path_prompt = new_input("Enter local path...", false, window, cx);
        let settings_openvsx_url = new_input("https://open-vsx.org/api", false, window, cx);

        let mut subs = Vec::new();

        macro_rules! bind_change {
            ($ent:expr, $assign:expr) => {{
                let m = model.clone();
                subs.push(cx.subscribe_in(
                    &$ent,
                    window,
                    move |_, input, ev: &InputEvent, _win, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let v = input.read(cx).value().to_string();
                            m.update(cx, |st, cx| {
                                ($assign)(st, v, &mut *cx);
                                cx.notify();
                            });
                        }
                    },
                ));
            }};
        }

        // Find query: live search + Enter for next match
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &find_query,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            st.wb.find_bar.query = v;
                            run_live_find(st, cx);
                            cx.notify();
                        });
                    }
                    InputEvent::PressEnter { shift, .. } => {
                        m.update(cx, |st, cx| {
                            let mut measurer = st.measurer(cx);
                            if let Some(idx) = st.wb.active_tab
                                && let Some(tab) = st.wb.tabs.get_mut(idx)
                            {
                                if *shift {
                                    let _ = tab.editor.find_previous_search_match(&mut measurer);
                                } else {
                                    let _ = tab.editor.find_next_search_match(&mut measurer);
                                }
                                st.wb.find_bar.last_state = tab.editor.search_state().ok();
                                tab.render_model = None;
                                tab.ensure_cursor_comfort = true;
                            }
                            cx.notify();
                        });
                    }
                    _ => {}
                },
            ));
        }

        bind_change!(find_replace, |st: &mut WorkbenchModel, v, _| {
            st.wb.find_bar.replace_with = v;
        });

        // Explorer root input: Change + Enter to navigate
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &explorer_root,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            match st.wb.explorer_mode {
                                ExplorerMode::Local => st.wb.local_tree.root_input = v,
                                ExplorerMode::Remote => st.wb.remote_tree.root_input = v,
                            }
                            cx.notify();
                        });
                    }
                    InputEvent::PressEnter { .. } => {
                        let v = input.read(cx).value().trim().to_string();
                        if !v.is_empty() {
                            m.update(cx, |st, cx| {
                                st.wb.handle_file_tree_action(FileTreeAction::ChangeRoot(v));
                                cx.notify();
                            });
                        }
                    }
                    _ => {}
                },
            ));
        }

        // FS modal dialog input (NewFile / NewDir / Rename): Change + Enter to submit
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &fs_dialog_input,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            let tree = match st.wb.explorer_mode {
                                ExplorerMode::Local => &mut st.wb.local_tree,
                                ExplorerMode::Remote => &mut st.wb.remote_tree,
                            };
                            match tree.pending_dialog.as_mut() {
                                Some(FsDialogState::NewFile { name, .. })
                                | Some(FsDialogState::NewDir { name, .. }) => *name = v,
                                Some(FsDialogState::Rename { new_name, .. }) => *new_name = v,
                                _ => {}
                            }
                            cx.notify();
                        });
                    }
                    InputEvent::PressEnter { .. } => {
                        m.update(cx, |st, cx| {
                            submit_active_fs_dialog(st);
                            cx.notify();
                        });
                    }
                    _ => {}
                },
            ));
        }

        // Plugins sidebar
        bind_change!(plugins_search, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.search = v;
        });
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &openvsx_query,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            st.wb.plugin_form.openvsx_query = v;
                            cx.notify();
                        });
                    }
                    InputEvent::PressEnter { .. } => {
                        m.update(cx, |st, cx| {
                            if !st.wb.plugin_form.openvsx_loading {
                                st.wb.plugin_form.openvsx_loaded_once = true;
                                let q = st.wb.plugin_form.openvsx_query.clone();
                                let c = st.wb.plugin_form.openvsx_category.clone();
                                st.wb.handle_plugins_panel_action(
                                    PluginsPanelAction::SearchOpenVsx {
                                        query: q,
                                        category: c,
                                    },
                                );
                                cx.notify();
                            }
                        });
                    }
                    _ => {}
                },
            ));
        }

        bind_change!(custom_plugin_id, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.id = v;
        });
        bind_change!(custom_plugin_name, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.name = v;
        });
        bind_change!(custom_plugin_lang, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.language_id = v;
        });
        bind_change!(custom_plugin_exts, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.extensions = v;
        });
        bind_change!(custom_plugin_cmd, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.command = v;
        });
        bind_change!(custom_plugin_args, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.args = v;
        });
        bind_change!(inline_lsp_cmd, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.lsp_edit_command = v;
        });
        bind_change!(inline_lsp_args, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.lsp_edit_args = v;
        });
        bind_change!(inline_lsp_triggers, |st: &mut WorkbenchModel, v, _| {
            st.wb.plugin_form.lsp_edit_triggers = v;
        });

        // Extension detail LSP fields
        bind_change!(ext_lsp_cmd, |st: &mut WorkbenchModel, v, _| {
            if let Some(d) = &mut st.wb.extension_detail {
                d.lsp_command = v;
            }
        });
        bind_change!(ext_lsp_args, |st: &mut WorkbenchModel, v, _| {
            if let Some(d) = &mut st.wb.extension_detail {
                d.lsp_args = v;
            }
        });
        bind_change!(ext_lsp_langs, |st: &mut WorkbenchModel, v, _| {
            if let Some(d) = &mut st.wb.extension_detail {
                d.lsp_languages = v;
            }
        });
        bind_change!(ext_lsp_triggers, |st: &mut WorkbenchModel, v, _| {
            if let Some(d) = &mut st.wb.extension_detail {
                d.lsp_triggers = v;
            }
        });
        bind_change!(ext_lsp_install_cmd, |st: &mut WorkbenchModel, v, _| {
            if let Some(d) = &mut st.wb.extension_detail {
                d.lsp_install_cmd = v;
            }
        });
        bind_change!(ext_lsp_target_ver, |st: &mut WorkbenchModel, v, _| {
            if let Some(d) = &mut st.wb.extension_detail {
                d.lsp_target_version = v;
            }
        });

        // Connect modal SSH + Relay fields
        bind_change!(ssh_alias, |st: &mut WorkbenchModel, v, _| {
            st.wb.connect_modal.form.name = v;
        });
        bind_change!(ssh_host, |st: &mut WorkbenchModel, v, _| {
            st.wb.connect_modal.form.host = v;
        });
        bind_change!(ssh_port, |st: &mut WorkbenchModel, v: String, _| {
            st.ssh_port_text = v.clone();
            if let Ok(p) = v.trim().parse::<u16>()
                && p > 0
            {
                st.wb.connect_modal.form.port = p;
                st.last_ssh_port_synced = p;
            }
        });
        bind_change!(ssh_user, |st: &mut WorkbenchModel, v, _| {
            st.wb.connect_modal.form.username = v;
        });
        bind_change!(ssh_dir, |st: &mut WorkbenchModel, v, _| {
            st.wb.connect_modal.form.default_dir = v;
        });
        bind_change!(ssh_key_file, |st: &mut WorkbenchModel, v, _| {
            match &mut st.wb.connect_modal.form.auth {
                AuthConfig::KeyFile { path } => *path = v,
                AuthConfig::AskPassword => {
                    st.wb.connect_modal.form.auth = AuthConfig::KeyFile { path: v };
                }
            }
        });
        bind_change!(ssh_password, |st: &mut WorkbenchModel, v, _| {
            st.wb.connect_modal.password_buf = v;
        });
        bind_change!(ssh_passphrase, |st: &mut WorkbenchModel, v, _| {
            st.wb.connect_modal.passphrase_buf = v;
        });
        bind_change!(relay_url, |st: &mut WorkbenchModel, v, _| {
            st.wb.connect_modal.relay_url = v;
        });
        bind_change!(relay_token, |st: &mut WorkbenchModel, v, _| {
            st.wb.connect_modal.relay_token = v;
        });
        bind_change!(relay_dir, |st: &mut WorkbenchModel, v, _| {
            st.wb.connect_modal.relay_override_root = v;
        });

        // Quick run: Change + Enter to execute
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &quick_run_cmd,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            st.wb.quick_run.custom_command = v;
                            cx.notify();
                        });
                    }
                    InputEvent::PressEnter { .. } => {
                        m.update(cx, |st, cx| {
                            let cmd = st.wb.quick_run.custom_command.trim().to_string();
                            if !cmd.is_empty() {
                                let active_file = st
                                    .wb
                                    .active_tab
                                    .and_then(|i| st.wb.tabs.get(i))
                                    .filter(|t| t.source.is_remote())
                                    .map(|t| t.path.clone());
                                let root_dir = st.wb.remote_tree.root_dir.clone();
                                let expanded = crate::views::modals::expand_run_template(
                                    &cmd,
                                    active_file.as_deref(),
                                    &root_dir,
                                );
                                st.wb.quick_run.open = false;
                                st.wb.run_command_in_terminal(expanded);
                                cx.notify();
                            }
                        });
                    }
                    _ => {}
                },
            ));
        }

        // Rename symbol modal: Change + Enter
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &rename_symbol,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            st.wb.rename_modal.new_name = v;
                            cx.notify();
                        });
                    }
                    InputEvent::PressEnter { .. } => {
                        m.update(cx, |st, cx| {
                            let name = st.wb.rename_modal.new_name.trim().to_string();
                            if !name.is_empty() {
                                st.wb.rename_modal.open = false;
                                st.wb.submit_lsp_rename(name);
                                cx.notify();
                            }
                        });
                    }
                    _ => {}
                },
            ));
        }

        // Document symbol outline modal
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &symbol_outline_query,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            st.wb.symbol_outline.query = v;
                            st.wb.symbol_outline.selected = 0;
                            cx.notify();
                        });
                    }
                    InputEvent::PressEnter { .. } => {
                        m.update(cx, |st, cx| {
                            let q = st.wb.symbol_outline.query.trim().to_ascii_lowercase();
                            let filtered: Vec<usize> = st
                                .wb
                                .symbol_outline
                                .symbols
                                .iter()
                                .enumerate()
                                .filter(|(_, s)| {
                                    q.is_empty()
                                        || s.name.to_ascii_lowercase().contains(&q)
                                        || s.container_name
                                            .as_deref()
                                            .is_some_and(|c| c.to_ascii_lowercase().contains(&q))
                                })
                                .map(|(i, _)| i)
                                .collect();
                            if !filtered.is_empty() {
                                let pick = filtered
                                    [st.wb.symbol_outline.selected.min(filtered.len() - 1)];
                                let sym = &st.wb.symbol_outline.symbols[pick];
                                let line = sym.selection_range.start.line as usize;
                                let col = sym.selection_range.start.character as usize;
                                st.wb.symbol_outline.open = false;
                                st.wb.goto_symbol_in_active_tab(line, col);
                                st.wb.pending_editor_focus = true;
                                cx.notify();
                            }
                        });
                    }
                    _ => {}
                },
            ));
        }

        // Workspace symbols modal
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &workspace_symbol_query,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            st.wb.workspace_symbol.query = v;
                            st.wb.workspace_symbol.query_changed_at = Some(Instant::now());
                            cx.notify();
                        });
                    }
                    InputEvent::PressEnter { .. } => {
                        m.update(cx, |st, cx| {
                            if !st.wb.workspace_symbol.results.is_empty() {
                                let idx = st
                                    .wb
                                    .workspace_symbol
                                    .selected
                                    .min(st.wb.workspace_symbol.results.len() - 1);
                                let sym = st.wb.workspace_symbol.results[idx].clone();
                                let is_remote = st.wb.workspace_symbol.scope
                                    == Some(yare_workbench::state::LspScope::Remote);
                                let path = yare_lsp::uri_to_path(&sym.location.uri, is_remote);
                                st.wb.workspace_symbol.open = false;
                                st.wb.jump_to_location(
                                    path,
                                    is_remote,
                                    sym.location.range.start.line as usize,
                                    sym.location.range.start.character as usize,
                                );
                                cx.notify();
                            }
                        });
                    }
                    _ => {}
                },
            ));
        }

        // Path prompt dialog
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &path_prompt,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            if let Some(p) = &mut st.wb.path_prompt {
                                p.input = v;
                            }
                            cx.notify();
                        });
                    }
                    InputEvent::PressEnter { .. } => {
                        m.update(cx, |st, cx| {
                            submit_path_prompt(st);
                            cx.notify();
                        });
                    }
                    _ => {}
                },
            ));
        }

        // Settings OpenVSX API URL
        {
            let m = model.clone();
            subs.push(cx.subscribe_in(
                &settings_openvsx_url,
                window,
                move |_, input, ev: &InputEvent, _win, cx| match ev {
                    InputEvent::Change => {
                        let v = input.read(cx).value().to_string();
                        m.update(cx, |st, cx| {
                            st.wb.config.openvsx_url = v;
                            cx.notify();
                        });
                    }
                    InputEvent::Blur | InputEvent::PressEnter { .. } => {
                        m.update(cx, |st, cx| {
                            if st.wb.config.openvsx_url.trim().is_empty() {
                                st.wb.config.openvsx_url =
                                    yare_plugin::DEFAULT_OPENVSX_URL.to_string();
                            }
                            let _ = save_config(&st.wb.config);
                            cx.notify();
                        });
                    }
                    _ => {}
                },
            ));
        }

        Self {
            find_query,
            find_replace,
            explorer_root,
            fs_dialog_input,
            plugins_search,
            openvsx_query,
            custom_plugin_id,
            custom_plugin_name,
            custom_plugin_lang,
            custom_plugin_exts,
            custom_plugin_cmd,
            custom_plugin_args,
            inline_lsp_cmd,
            inline_lsp_args,
            inline_lsp_triggers,
            ext_lsp_cmd,
            ext_lsp_args,
            ext_lsp_langs,
            ext_lsp_triggers,
            ext_lsp_install_cmd,
            ext_lsp_target_ver,
            ssh_alias,
            ssh_host,
            ssh_port,
            ssh_user,
            ssh_dir,
            ssh_key_file,
            ssh_password,
            ssh_passphrase,
            relay_url,
            relay_token,
            relay_dir,
            quick_run_cmd,
            rename_symbol,
            symbol_outline_query,
            workspace_symbol_query,
            path_prompt,
            settings_openvsx_url,
            _subscriptions: subs,
        }
    }

    /// Synchronizes programmatic changes in [`WorkbenchModel`] back into the visible [`InputState`]
    /// entities and fulfills any one-shot `request_focus` flags.
    pub fn sync_from_model(
        &self,
        model: &Entity<WorkbenchModel>,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Snapshot values & consume one-shot focus requests in a single update pass
        let snap = model.update(cx, |st, _| {
            let root_input = match st.wb.explorer_mode {
                ExplorerMode::Local => st.wb.local_tree.root_input.clone(),
                ExplorerMode::Remote => st.wb.remote_tree.root_input.clone(),
            };
            let fs_dialog_val = {
                let tree = match st.wb.explorer_mode {
                    ExplorerMode::Local => &st.wb.local_tree,
                    ExplorerMode::Remote => &st.wb.remote_tree,
                };
                match &tree.pending_dialog {
                    Some(FsDialogState::NewFile { name, .. })
                    | Some(FsDialogState::NewDir { name, .. }) => Some(name.clone()),
                    Some(FsDialogState::Rename { new_name, .. }) => Some(new_name.clone()),
                    _ => None,
                }
            };
            if st.wb.connect_modal.form.port != st.last_ssh_port_synced {
                st.last_ssh_port_synced = st.wb.connect_modal.form.port;
                st.ssh_port_text = st.wb.connect_modal.form.port.to_string();
            }
            let ssh_key = match &st.wb.connect_modal.form.auth {
                AuthConfig::KeyFile { path } => path.clone(),
                AuthConfig::AskPassword => String::new(),
            };
            let focus_find = std::mem::take(&mut st.wb.find_bar.request_focus);
            let focus_quick_run = std::mem::take(&mut st.wb.quick_run.request_focus);
            let focus_rename = std::mem::take(&mut st.wb.rename_modal.request_focus);
            let focus_outline = std::mem::take(&mut st.wb.symbol_outline.request_focus);
            let focus_ws_sym = std::mem::take(&mut st.wb.workspace_symbol.request_focus);
            let focus_path_prompt = st
                .wb
                .path_prompt
                .as_mut()
                .map(|p| std::mem::take(&mut p.request_focus))
                .unwrap_or(false);

            let ext_lsp = st.wb.extension_detail.as_ref().map(|d| {
                (
                    d.lsp_command.clone(),
                    d.lsp_args.clone(),
                    d.lsp_languages.clone(),
                    d.lsp_triggers.clone(),
                    d.lsp_install_cmd.clone(),
                    d.lsp_target_version.clone(),
                )
            });

            (
                st.wb.find_bar.open,
                st.wb.find_bar.query.clone(),
                st.wb.find_bar.replace_with.clone(),
                root_input,
                fs_dialog_val,
                st.wb.plugin_form.search.clone(),
                st.wb.plugin_form.openvsx_query.clone(),
                st.wb.plugin_form.open,
                (
                    st.wb.plugin_form.id.clone(),
                    st.wb.plugin_form.name.clone(),
                    st.wb.plugin_form.language_id.clone(),
                    st.wb.plugin_form.extensions.clone(),
                    st.wb.plugin_form.command.clone(),
                    st.wb.plugin_form.args.clone(),
                ),
                st.wb.plugin_form.lsp_edit_plugin_id.is_some(),
                (
                    st.wb.plugin_form.lsp_edit_command.clone(),
                    st.wb.plugin_form.lsp_edit_args.clone(),
                    st.wb.plugin_form.lsp_edit_triggers.clone(),
                ),
                ext_lsp,
                st.wb.connect_modal.open,
                (
                    st.wb.connect_modal.form.name.clone(),
                    st.wb.connect_modal.form.host.clone(),
                    st.ssh_port_text.clone(),
                    st.wb.connect_modal.form.username.clone(),
                    st.wb.connect_modal.form.default_dir.clone(),
                    ssh_key,
                    st.wb.connect_modal.password_buf.clone(),
                    st.wb.connect_modal.passphrase_buf.clone(),
                    st.wb.connect_modal.relay_url.clone(),
                    st.wb.connect_modal.relay_token.clone(),
                    st.wb.connect_modal.relay_override_root.clone(),
                ),
                st.wb.quick_run.open,
                st.wb.quick_run.custom_command.clone(),
                st.wb.rename_modal.open,
                st.wb.rename_modal.new_name.clone(),
                st.wb.symbol_outline.open,
                st.wb.symbol_outline.query.clone(),
                st.wb.workspace_symbol.open,
                st.wb.workspace_symbol.query.clone(),
                st.wb.path_prompt.as_ref().map(|p| p.input.clone()),
                st.wb.settings_open,
                st.wb.config.openvsx_url.clone(),
                (
                    focus_find,
                    focus_quick_run,
                    focus_rename,
                    focus_outline,
                    focus_ws_sym,
                    focus_path_prompt,
                ),
            )
        });

        let (
            find_open,
            find_q,
            find_r,
            root_in,
            fs_val,
            p_search,
            ovsx_q,
            p_form_open,
            p_form,
            inline_lsp_open,
            inline_lsp,
            ext_lsp,
            conn_open,
            conn,
            qr_open,
            qr_cmd,
            ren_open,
            ren_val,
            out_open,
            out_q,
            ws_open,
            ws_q,
            path_val,
            settings_open,
            ovsx_url,
            focus,
        ) = snap;

        if find_open {
            sync_input_value(&self.find_query, &find_q, window, cx);
            sync_input_value(&self.find_replace, &find_r, window, cx);
        }
        sync_input_value(&self.explorer_root, &root_in, window, cx);
        if let Some(v) = fs_val {
            sync_input_value(&self.fs_dialog_input, &v, window, cx);
        }
        sync_input_value(&self.plugins_search, &p_search, window, cx);
        sync_input_value(&self.openvsx_query, &ovsx_q, window, cx);
        if p_form_open {
            sync_input_value(&self.custom_plugin_id, &p_form.0, window, cx);
            sync_input_value(&self.custom_plugin_name, &p_form.1, window, cx);
            sync_input_value(&self.custom_plugin_lang, &p_form.2, window, cx);
            sync_input_value(&self.custom_plugin_exts, &p_form.3, window, cx);
            sync_input_value(&self.custom_plugin_cmd, &p_form.4, window, cx);
            sync_input_value(&self.custom_plugin_args, &p_form.5, window, cx);
        }
        if inline_lsp_open {
            sync_input_value(&self.inline_lsp_cmd, &inline_lsp.0, window, cx);
            sync_input_value(&self.inline_lsp_args, &inline_lsp.1, window, cx);
            sync_input_value(&self.inline_lsp_triggers, &inline_lsp.2, window, cx);
        }
        if let Some(e) = ext_lsp {
            sync_input_value(&self.ext_lsp_cmd, &e.0, window, cx);
            sync_input_value(&self.ext_lsp_args, &e.1, window, cx);
            sync_input_value(&self.ext_lsp_langs, &e.2, window, cx);
            sync_input_value(&self.ext_lsp_triggers, &e.3, window, cx);
            sync_input_value(&self.ext_lsp_install_cmd, &e.4, window, cx);
            sync_input_value(&self.ext_lsp_target_ver, &e.5, window, cx);
        }
        if conn_open {
            sync_input_value(&self.ssh_alias, &conn.0, window, cx);
            sync_input_value(&self.ssh_host, &conn.1, window, cx);
            sync_input_value(&self.ssh_port, &conn.2, window, cx);
            sync_input_value(&self.ssh_user, &conn.3, window, cx);
            sync_input_value(&self.ssh_dir, &conn.4, window, cx);
            sync_input_value(&self.ssh_key_file, &conn.5, window, cx);
            sync_input_value(&self.ssh_password, &conn.6, window, cx);
            sync_input_value(&self.ssh_passphrase, &conn.7, window, cx);
            sync_input_value(&self.relay_url, &conn.8, window, cx);
            sync_input_value(&self.relay_token, &conn.9, window, cx);
            sync_input_value(&self.relay_dir, &conn.10, window, cx);
        }
        if qr_open {
            sync_input_value(&self.quick_run_cmd, &qr_cmd, window, cx);
        }
        if ren_open {
            sync_input_value(&self.rename_symbol, &ren_val, window, cx);
        }
        if out_open {
            sync_input_value(&self.symbol_outline_query, &out_q, window, cx);
        }
        if ws_open {
            sync_input_value(&self.workspace_symbol_query, &ws_q, window, cx);
        }
        if let Some(v) = path_val {
            sync_input_value(&self.path_prompt, &v, window, cx);
        }
        if settings_open {
            sync_input_value(&self.settings_openvsx_url, &ovsx_url, window, cx);
        }

        // One-shot focus fulfillment
        if focus.0 && find_open {
            self.find_query.update(cx, |s, cx| s.focus(window, cx));
        }
        if focus.1 && qr_open {
            self.quick_run_cmd.update(cx, |s, cx| s.focus(window, cx));
        }
        if focus.2 && ren_open {
            self.rename_symbol.update(cx, |s, cx| s.focus(window, cx));
        }
        if focus.3 && out_open {
            self.symbol_outline_query
                .update(cx, |s, cx| s.focus(window, cx));
        }
        if focus.4 && ws_open {
            self.workspace_symbol_query
                .update(cx, |s, cx| s.focus(window, cx));
        }
        if focus.5 {
            self.path_prompt.update(cx, |s, cx| s.focus(window, cx));
        }
    }
}

pub fn run_live_find(st: &mut WorkbenchModel, cx: &App) {
    let mut measurer = st.measurer(cx);
    let Some(idx) = st.wb.active_tab else {
        return;
    };
    let Some(tab) = st.wb.tabs.get_mut(idx) else {
        return;
    };
    if st.wb.find_bar.query.is_empty() {
        let _ = tab.editor.clear_search();
        st.wb.find_bar.last_state = None;
    } else {
        let _ = tab.editor.search(
            &st.wb.find_bar.query,
            &st.wb.find_bar.options,
            &mut measurer,
        );
        st.wb.find_bar.last_state = tab.editor.search_state().ok();
    }
    tab.render_model = None;
}

pub fn submit_active_fs_dialog(st: &mut WorkbenchModel) {
    let mode = st.wb.explorer_mode;
    let tree = match mode {
        ExplorerMode::Local => &mut st.wb.local_tree,
        ExplorerMode::Remote => &mut st.wb.remote_tree,
    };
    let Some(dialog) = tree.pending_dialog.take() else {
        return;
    };
    let join = |parent: &str, child: &str| match mode {
        ExplorerMode::Local => join_local_path(parent, child),
        ExplorerMode::Remote => join_remote_path(parent, child),
    };
    let parent_of = |path: &str| match mode {
        ExplorerMode::Local => parent_local_path(path),
        ExplorerMode::Remote => parent_remote_path(path),
    };
    match dialog {
        FsDialogState::NewFile { parent_dir, name } => {
            if !name.trim().is_empty() {
                let path = join(&parent_dir, name.trim());
                st.wb.handle_file_tree_action(FileTreeAction::CreateFile {
                    parent_dir,
                    path,
                });
            }
        }
        FsDialogState::NewDir { parent_dir, name } => {
            if !name.trim().is_empty() {
                let path = join(&parent_dir, name.trim());
                st.wb
                    .handle_file_tree_action(FileTreeAction::CreateDir { parent_dir, path });
            }
        }
        FsDialogState::Rename { old_path, new_name } => {
            if !new_name.trim().is_empty() {
                let parent = parent_of(&old_path);
                let new_path = join(&parent, new_name.trim());
                st.wb
                    .handle_file_tree_action(FileTreeAction::Rename { old_path, new_path });
            }
        }
        FsDialogState::ConfirmDelete { entry } => {
            st.wb.handle_file_tree_action(FileTreeAction::Delete(entry));
        }
    }
}

pub fn submit_path_prompt(st: &mut WorkbenchModel) {
    let Some(prompt) = st.wb.path_prompt.take() else {
        return;
    };
    let trimmed = prompt.input.trim();
    if trimmed.is_empty() {
        return;
    }
    let p = PathBuf::from(trimmed);
    match prompt.kind {
        DialogKind::OpenFile => st.wb.open_local_file(p),
        DialogKind::OpenFolder => st.wb.open_local_folder(p),
        DialogKind::AddWorkspaceFolder => st.wb.add_local_workspace_folder(p),
        DialogKind::SaveAs { tab_index } => st.wb.save_tab_to_local_path(tab_index, p),
        DialogKind::ImportExtension => st.wb.import_local_extension(p),
    }
}
