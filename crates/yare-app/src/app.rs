use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, Id, Key, Pos2, Rect, RichText, Stroke, Vec2, Window};
use sweeteditor::TextMeasurer;
use yare_lsp::uri_to_path;
use yare_remote::{load_ssh_config_hosts, save_config};
use yare_syntax::GrammarBackend;
use yare_workbench::{
    RepaintNotifier, TextMeasurerFactory, Workbench, open_directory_in_os,
};

use crate::crash;
use crate::state::{
    BottomPanelTab, DialogKind, ExplorerMode, LspBinaryStatus, LspScope, LspServerSlot,
    SidebarView, TabSource,
};
use crate::ui::activity_bar::{ActivityBarAction, show_activity_bar};
use crate::ui::connect_modal::{ConnectModalAction, show_connect_modal};
use crate::ui::editor_view::{OwnedEguiTextMeasurer, show_editor_view};
use crate::ui::extension_detail::show_extension_detail;
use crate::ui::file_tree::show_file_tree;
use crate::ui::lsp_popups::{
    CallHierarchyAction, WorkspaceSymbolAction, show_call_hierarchy_modal, show_code_action_popup,
    show_references_panel, show_rename_modal, show_signature_help_popup, show_symbol_outline_modal,
    show_workspace_symbol_modal,
};
use crate::ui::plugins_panel::show_plugins_panel;
use crate::ui::problems_panel::show_problems_panel;
use crate::ui::quick_run::{QuickRunAction, show_quick_run_modal};
use crate::ui::tab_bar::{TabBarAction, show_tab_bar};
use crate::ui::terminal_panel::{TerminalPanelAction, show_terminal_panel};
use crate::ui::theme;
use crate::ui::top_bar::{TopBarAction, show_top_bar};

struct EguiRepaintNotifier(egui::Context);

impl RepaintNotifier for EguiRepaintNotifier {
    fn request_repaint(&self) {
        self.0.request_repaint();
    }

    fn request_repaint_after(&self, delay: Duration) {
        self.0.request_repaint_after(delay);
    }

    fn copy_text(&self, text: String) {
        self.0.copy_text(text);
    }
}

struct EguiMeasurerFactory(egui::Context);

impl TextMeasurerFactory for EguiMeasurerFactory {
    fn create(&self, font_size: f32) -> Box<dyn TextMeasurer> {
        Box::new(OwnedEguiTextMeasurer::new(self.0.clone(), font_size))
    }
}

pub struct YareApp {
    wb: Workbench,
    last_editor_canvas_rect: Rect,
    editor_focus_id: Id,
    terminal_focus_id: Id,
    applied_theme_revision: u64,
}

impl Deref for YareApp {
    type Target = Workbench;

    fn deref(&self) -> &Self::Target {
        &self.wb
    }
}

impl DerefMut for YareApp {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.wb
    }
}

impl YareApp {
    pub fn new(cc: &eframe::CreationContext<'_>, startup_paths: Vec<PathBuf>) -> Self {
        crate::fonts::configure_fonts(&cc.egui_ctx);
        theme::apply_egui_theme(&cc.egui_ctx);

        let notifier = Arc::new(EguiRepaintNotifier(cc.egui_ctx.clone()));
        let measurer_factory = Arc::new(EguiMeasurerFactory(cc.egui_ctx.clone()));
        let wb = Workbench::new(notifier, measurer_factory, startup_paths);
        let initial_rev = wb.theme_revision;
        theme::set_active_theme(&cc.egui_ctx, theme::UiTheme::from_workbench(wb.active_theme));

        Self {
            wb,
            last_editor_canvas_rect: Rect::NOTHING,
            editor_focus_id: Id::unique("yare_sweeteditor_canvas"),
            terminal_focus_id: Id::unique("yare_remote_terminal_canvas"),
            applied_theme_revision: initial_rev,
        }
    }

    fn sync_egui_theme_if_changed(&mut self, ctx: &egui::Context) {
        if self.applied_theme_revision != self.wb.theme_revision {
            self.applied_theme_revision = self.wb.theme_revision;
            theme::set_active_theme(ctx, theme::UiTheme::from_workbench(self.wb.active_theme));
        }
    }
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for path in dropped {
            self.open_local_path_auto(&path);
        }
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let editor_has_focus = ctx.memory(|m| m.has_focus(self.editor_focus_id));
        let (
            f5,
            ctrl_shift_r,
            ctrl_backtick,
            ctrl_j,
            ctrl_b,
            ctrl_n,
            ctrl_o,
            ctrl_shift_o,
            ctrl_s,
            ctrl_shift_s,
            ctrl_t,
            ctrl_w,
            ctrl_shift_x,
            alt_z,
        ) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            let shift = i.modifiers.shift;
            let alt = i.modifiers.alt;
            (
                i.key_pressed(Key::F5),
                ctrl && shift && i.key_pressed(Key::R),
                ctrl && i.key_pressed(Key::Backtick),
                ctrl && !shift && i.key_pressed(Key::J),
                ctrl && !shift && i.key_pressed(Key::B),
                ctrl && !shift && i.key_pressed(Key::N),
                ctrl && !shift && i.key_pressed(Key::O),
                ctrl && shift && i.key_pressed(Key::O),
                ctrl && !shift && i.key_pressed(Key::S),
                ctrl && shift && i.key_pressed(Key::S),
                ctrl && !shift && i.key_pressed(Key::T),
                ctrl && !shift && i.key_pressed(Key::W),
                ctrl && shift && i.key_pressed(Key::X),
                alt && !ctrl && i.key_pressed(Key::Z),
            )
        });

        if (f5 || ctrl_shift_r) && self.connection_info.is_some() {
            self.quick_run.open = true;
            self.quick_run.request_focus = true;
        }
        if ctrl_backtick || ctrl_j {
            self.terminal_visible = !self.terminal_visible;
        }
        if ctrl_b {
            self.sidebar_visible = !self.sidebar_visible;
        }
        if ctrl_n {
            self.create_untitled_tab();
        }
        if ctrl_shift_o && !editor_has_focus {
            self.spawn_file_dialog(DialogKind::OpenFolder);
        } else if ctrl_o {
            self.spawn_file_dialog(DialogKind::OpenFile);
        }
        if ctrl_t && !editor_has_focus {
            self.open_workspace_symbols();
        }
        if ctrl_shift_s
            && let Some(idx) = self.active_tab
        {
            self.spawn_file_dialog(DialogKind::SaveAs { tab_index: idx });
        } else if ctrl_s
            && !editor_has_focus
            && let Some(idx) = self.active_tab
        {
            self.request_save_tab(idx);
        }
        if ctrl_w
            && let Some(idx) = self.active_tab
        {
            self.request_close_tab(idx);
        }
        if ctrl_shift_x {
            if self.sidebar_visible && self.sidebar_view == SidebarView::Plugins {
                self.sidebar_visible = false;
            } else {
                self.sidebar_visible = true;
                self.sidebar_view = SidebarView::Plugins;
            }
        }
        if alt_z {
            self.toggle_word_wrap();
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
                let target = if prompt.is_remote {
                    "on the remote host"
                } else {
                    "to disk"
                };
                ui.label(format!(
                    "Do you want to save the changes you made to `{}` {target}?",
                    prompt.title
                ));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Save").color(theme::text_on_accent()))
                                .fill(theme::accent_blue()),
                        )
                        .clicked()
                    {
                        let is_untitled = self
                            .tabs
                            .get(prompt.tab_index)
                            .is_some_and(|t| matches!(t.source, TabSource::Untitled { .. }));
                        self.request_save_tab(prompt.tab_index);
                        if !is_untitled {
                            self.close_tab_immediate(prompt.tab_index);
                        }
                        keep = false;
                    }
                    if ui
                        .button(RichText::new("Don't Save").color(theme::accent_red()))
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

    fn show_path_prompt_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut prompt) = self.path_prompt.take() else {
            return;
        };
        let mut keep = true;
        let title = match prompt.kind {
            DialogKind::OpenFile => "Open Local File",
            DialogKind::OpenFolder => "Open Folder as Workspace",
            DialogKind::AddWorkspaceFolder => "Add Folder to Workspace",
            DialogKind::SaveAs { .. } => "Save File As",
            DialogKind::ImportExtension => "Import Extension Package (.yare / .vsix)",
        };
        let action_label = match prompt.kind {
            DialogKind::SaveAs { .. } => "Save",
            DialogKind::ImportExtension => "Import",
            DialogKind::AddWorkspaceFolder => "Add",
            _ => "Open",
        };

        Window::new(title)
            .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .fixed_size(Vec2::new(460.0, 110.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Enter local path:")
                        .size(12.0)
                        .color(theme::text_secondary()),
                );
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut prompt.input)
                        .desired_width(430.0)
                        .font(egui::TextStyle::Monospace),
                );
                if prompt.request_focus {
                    edit.request_focus();
                    prompt.request_focus = false;
                }
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if (ui
                        .add(
                            egui::Button::new(
                                RichText::new(action_label).color(theme::text_on_accent()),
                            )
                            .fill(theme::accent_blue()),
                        )
                        .clicked()
                        || enter)
                        && !prompt.input.trim().is_empty()
                    {
                        let p = PathBuf::from(prompt.input.trim());
                        match prompt.kind {
                            DialogKind::OpenFile => self.open_local_file(p),
                            DialogKind::OpenFolder => self.open_local_folder(p),
                            DialogKind::AddWorkspaceFolder => self.add_local_workspace_folder(p),
                            DialogKind::SaveAs { tab_index } => {
                                self.save_tab_to_local_path(tab_index, p);
                            }
                            DialogKind::ImportExtension => self.import_local_extension(p),
                        }
                        keep = false;
                    }
                    if ui.button("Cancel").clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        keep = false;
                    }
                });
            });

        if keep {
            self.path_prompt = Some(prompt);
        }
    }

    fn show_settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = self.settings_open;
        let available_themes = self.plugins.all_themes();
        let active_theme_id = self.resolved_active_theme_id();
        let mut theme_changed_to: Option<Option<String>> = None;
        let mut save_registry_url = false;
        let mut auto_check_toggled_to: Option<bool> = None;

        Window::new("Editor Settings")
            .anchor(Align2::LEFT_BOTTOM, egui::vec2(56.0, -34.0))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_min_width(320.0);
                egui::Grid::new("yare_settings_grid")
                    .num_columns(2)
                    .spacing([14.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Color Theme:");
                        let current_theme_label = active_theme_id
                            .as_deref()
                            .and_then(|id| {
                                available_themes
                                    .iter()
                                    .find(|th| th.id == id)
                                    .map(|th| th.label.clone())
                            })
                            .unwrap_or_else(|| "Minimal Default".to_string());
                        egui::ComboBox::from_id_salt("yare_color_theme_combo")
                            .width(190.0)
                            .selected_text(current_theme_label)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        active_theme_id.is_none(),
                                        "Minimal Default",
                                    )
                                    .clicked()
                                {
                                    theme_changed_to = Some(None);
                                }
                                for th in &available_themes {
                                    let selected =
                                        active_theme_id.as_deref() == Some(th.id.as_str());
                                    if ui.selectable_label(selected, &th.label).clicked() {
                                        theme_changed_to = Some(Some(th.id.clone()));
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label("OpenVSX API:");
                        let reg_edit = ui.add(
                            egui::TextEdit::singleline(&mut self.config.openvsx_url)
                                .desired_width(190.0)
                                .hint_text("https://open-vsx.org/api")
                                .clip_text(true),
                        );
                        if reg_edit.lost_focus() {
                            save_registry_url = true;
                        }
                        ui.end_row();

                        ui.label("Font Size:");
                        ui.horizontal(|ui| {
                            if ui.small_button(" - ").clicked() {
                                self.adjust_font_size(-1.0);
                            }
                            ui.label(
                                RichText::new(format!("{:.0} px", self.config.editor.font_size))
                                    .monospace(),
                            );
                            if ui.small_button(" + ").clicked() {
                                self.adjust_font_size(1.0);
                            }
                        });
                        ui.end_row();

                        ui.label("Word Wrap:");
                        let mut wrap = self.config.editor.wrap_lines;
                        if ui.checkbox(&mut wrap, "Wrap long lines (Alt+Z)").changed() {
                            self.toggle_word_wrap();
                        }
                        ui.end_row();

                        ui.label("Tab Size:");
                        ui.horizontal(|ui| {
                            for size in [2u8, 4u8, 8u8] {
                                if ui
                                    .selectable_label(
                                        self.config.editor.tab_size == size,
                                        format!("{size}"),
                                    )
                                    .clicked()
                                {
                                    self.config.editor.tab_size = size;
                                    self.apply_indent_settings();
                                }
                            }
                        });
                        ui.end_row();

                        ui.label("Indentation:");
                        let mut spaces = self.config.editor.insert_spaces;
                        if ui.checkbox(&mut spaces, "Insert spaces").changed() {
                            self.config.editor.insert_spaces = spaces;
                            self.apply_indent_settings();
                        }
                        ui.end_row();

                        ui.label("LSP Updates:");
                        let mut auto_check = self.config.auto_check_lsp_updates;
                        if ui
                            .checkbox(&mut auto_check, "Check for LSP updates on startup")
                            .on_hover_text(
                                "Master switch: automatically query upstream registries for newer LSP server versions when yare launches (can also be toggled per plugin in LSP & Remote).",
                            )
                            .changed()
                        {
                            self.config.auto_check_lsp_updates = auto_check;
                            auto_check_toggled_to = Some(auto_check);
                        }
                        ui.end_row();
                    });
            });
        self.settings_open = open;

        if let Some(next_theme) = theme_changed_to {
            self.config.active_theme = Some(next_theme.unwrap_or_default());
            let _ = save_config(&self.config);
            self.sync_syntax_and_theme();
        }
        if save_registry_url {
            if self.config.openvsx_url.trim().is_empty() {
                self.config.openvsx_url = yare_plugin::DEFAULT_OPENVSX_URL.to_string();
            }
            let _ = save_config(&self.config);
        }
        if let Some(enabled) = auto_check_toggled_to {
            let _ = save_config(&self.config);
            if enabled {
                self.spawn_startup_lsp_update_checks();
            }
        }
    }

    fn show_status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;

            // Signature VS Code far-left Remote/Local indicator badge (`><`)
            let is_remote = self.connection_info.is_some();
            let badge_fill = if is_remote {
                theme::accent_remote()
            } else {
                theme::accent_blue()
            };
            let badge_text = if let Some(info) = &self.connection_info {
                format!(" ><  {} ", info.label)
            } else if self.connect_modal.connecting {
                " ><  Connecting... ".to_string()
            } else {
                " ><  Local ".to_string()
            };
            let badge_btn = egui::Button::new(
                RichText::new(badge_text)
                    .size(11.5)
                    .color(theme::text_on_accent()),
            )
            .fill(badge_fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::ZERO);
            if ui
                .add_sized(Vec2::new(0.0, 22.0), badge_btn)
                .on_hover_text("Open Remote Host Connection (SSH / Relay Tunnel)")
                .clicked()
            {
                self.connect_modal.open = true;
            }

            // VS Code live Problems counter (`✕ E  ▲ W`) — click to open Problems panel
            let (err_cnt, warn_cnt) = self.diagnostic_counts();
            let prob_text = format!("✕ {err_cnt}  ▲ {warn_cnt}");
            let prob_color = if err_cnt > 0 {
                theme::accent_red()
            } else if warn_cnt > 0 {
                theme::accent_amber()
            } else {
                theme::text_secondary()
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(prob_text).size(11.5).color(prob_color))
                        .frame(false),
                )
                .on_hover_text("Toggle Problems Panel (LSP Diagnostics)")
                .clicked()
            {
                if self.terminal_visible && self.bottom_panel_tab == BottomPanelTab::Problems {
                    self.terminal_visible = false;
                } else {
                    self.terminal_visible = true;
                    self.bottom_panel_tab = BottomPanelTab::Problems;
                }
            }

            if let Some(toast) = &self.toast {
                let color = if toast.is_error {
                    theme::accent_red()
                } else {
                    theme::accent_green()
                };
                ui.label(RichText::new(&toast.text).size(11.5).color(color));
            } else if is_remote {
                ui.label(
                    RichText::new("Zero-Local-Cache Remote Mode")
                        .size(11.5)
                        .color(theme::text_secondary()),
                );
            } else {
                ui.label(
                    RichText::new("Ready — Drop files here or press Ctrl+N / Ctrl+O")
                        .size(11.5)
                        .color(theme::text_secondary()),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.add_space(4.0);

                // Clickable font-size indicator
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("{:.0}px", self.config.editor.font_size))
                                .size(11.5)
                                .color(theme::text_secondary()),
                        )
                        .frame(false),
                    )
                    .on_hover_text("Open Editor Settings")
                    .clicked()
                {
                    self.settings_open = !self.settings_open;
                }

                // 1-click Color Theme switcher in Status Bar (lists all external .yare / .vsix themes)
                let status_themes = self.plugins.all_themes();
                let active_theme_id = self.resolved_active_theme_id();
                let mut status_select_theme: Option<Option<String>> = None;
                if !status_themes.is_empty() {
                    let active_label = active_theme_id
                        .as_deref()
                        .and_then(|id| {
                            status_themes
                                .iter()
                                .find(|th| th.id == id)
                                .map(|th| th.label.as_str())
                        })
                        .unwrap_or("Minimal Default");
                    let icon = if theme::current().is_light { "☀" } else { "◑" };
                    ui.menu_button(
                        RichText::new(format!("{icon} {active_label}"))
                            .size(11.5)
                            .color(theme::text_secondary()),
                        |ui| {
                            ui.set_min_width(180.0);
                            ui.label(
                                RichText::new("Color Theme")
                                    .size(11.0)
                                    .strong()
                                    .color(theme::text_secondary()),
                            );
                            ui.separator();
                            for th in &status_themes {
                                let selected = active_theme_id.as_deref() == Some(th.id.as_str());
                                let th_icon = if th.ui_theme.eq_ignore_ascii_case("vs")
                                    || th.ui_theme.eq_ignore_ascii_case("hc-light")
                                {
                                    "☀"
                                } else {
                                    "◑"
                                };
                                let mark = if selected { "✓" } else { "  " };
                                if ui
                                    .button(
                                        RichText::new(format!("{mark} {th_icon} {}", th.label))
                                            .size(12.0)
                                            .color(if selected {
                                                theme::text_bright()
                                            } else {
                                                theme::text_primary()
                                            }),
                                    )
                                    .clicked()
                                {
                                    status_select_theme = Some(Some(th.id.clone()));
                                    ui.close();
                                }
                            }
                            ui.separator();
                            let min_mark = if active_theme_id.is_none() { "✓" } else { "  " };
                            if ui
                                .button(
                                    RichText::new(format!("{min_mark} Minimal Default"))
                                        .size(12.0)
                                        .color(theme::text_secondary()),
                                )
                                .clicked()
                            {
                                status_select_theme = Some(None);
                                ui.close();
                            }
                        },
                    );
                }
                if let Some(next_theme) = status_select_theme {
                    self.config.active_theme = Some(next_theme.unwrap_or_default());
                    let _ = save_config(&self.config);
                    self.sync_syntax_and_theme();
                }

                let mut status_select_grammar: Option<(usize, Option<String>)> = None;
                if let Some(active_idx) = self.active_tab.filter(|&i| i < self.tabs.len()) {
                    let tab = &self.tabs[active_idx];
                    let pos = tab.editor.cursor_position();
                    let lang_name = tab.language_name.as_str();
                    let indent_str = if self.config.editor.insert_spaces {
                        format!("Spaces: {}", self.config.editor.tab_size)
                    } else {
                        format!("Tab Size: {}", self.config.editor.tab_size)
                    };

                    // Clickable per-file Syntax Highlighter selector (lets user pick among any
                    // competing SweetLine / TextMate plugins or disable highlighting for this file type)
                    if !tab.grammar_candidates.is_empty() {
                        let (hl_label, hl_color) = if tab.grammar_conflict_unresolved {
                            (
                                format!("⚠ Choose Highlighter ({})", tab.grammar_candidates.len()),
                                theme::accent_amber(),
                            )
                        } else if !tab.active_grammar_label.is_empty() {
                            let suffix = if tab.grammar_candidates.len() > 1 {
                                format!(" ({})", tab.grammar_candidates.len())
                            } else {
                                String::new()
                            };
                            let col = match tab.active_grammar_engine {
                                Some(GrammarBackend::SweetLine) => theme::accent_cyan(),
                                Some(GrammarBackend::TextMate) => theme::text_primary(),
                                None => theme::text_muted(),
                            };
                            (format!("{}{suffix}", tab.active_grammar_label), col)
                        } else {
                            (
                                format!("Syntax: Off ({})", tab.grammar_candidates.len()),
                                theme::text_muted(),
                            )
                        };
                        let candidates = tab.grammar_candidates.clone();
                        let current_gid = tab.active_grammar_id.clone();
                        ui.menu_button(
                            RichText::new(hl_label).size(11.5).color(hl_color),
                            |ui| {
                                ui.set_min_width(220.0);
                                ui.label(
                                    RichText::new("Select Syntax Highlight Plugin")
                                        .size(11.0)
                                        .strong()
                                        .color(theme::text_secondary()),
                                );
                                ui.separator();
                                for cand in &candidates {
                                    let selected = current_gid.as_deref() == Some(cand.id.as_str());
                                    let text = if selected {
                                        format!("✓ {}", cand.display_label())
                                    } else {
                                        format!("   {}", cand.display_label())
                                    };
                                    if ui
                                        .button(RichText::new(text).size(12.0).color(if selected {
                                            theme::text_bright()
                                        } else {
                                            theme::text_primary()
                                        }))
                                        .clicked()
                                    {
                                        status_select_grammar =
                                            Some((active_idx, Some(cand.id.clone())));
                                        ui.close();
                                    }
                                }
                                ui.separator();
                                let is_off = current_gid.is_none() && !tab.grammar_conflict_unresolved;
                                let off_text = if is_off {
                                    "✓ Plain Text (Disable)"
                                } else {
                                    "   Plain Text (Disable)"
                                };
                                if ui
                                    .button(RichText::new(off_text).size(12.0).color(theme::text_secondary()))
                                    .clicked()
                                {
                                    status_select_grammar = Some((active_idx, None));
                                    ui.close();
                                }
                            },
                        );
                    } else {
                        ui.label(
                            RichText::new(lang_name)
                                .size(11.5)
                                .color(theme::text_primary()),
                        );
                    }

                    // Live plugin-backed LSP status indicator (only displayed if an enabled plugin owns this file)
                    if let Some((lsp_key, _, plugin)) = self.tab_lsp_binding(tab) {
                        let (lsp_label, lsp_color, lsp_tip) = match self.lsp_servers.get(&lsp_key) {
                            Some(LspServerSlot::Ready {
                                server_name,
                                workspace_roots,
                                ..
                            }) => (
                                format!("LSP: {server_name}"),
                                theme::accent_green(),
                                format!(
                                    "Plugin `{}` active\nWorkspace: {}\n(Click to restart)",
                                    plugin.plugin_id,
                                    workspace_roots.join(", ")
                                ),
                            ),
                            Some(LspServerSlot::Starting {
                                plugin_name,
                                workspace_roots,
                            }) => (
                                format!("LSP: starting ({plugin_name})..."),
                                theme::accent_amber(),
                                format!(
                                    "Starting `{}` in {}...",
                                    plugin.command,
                                    workspace_roots.join(", ")
                                ),
                            ),
                            Some(LspServerSlot::Failed(err)) => (
                                format!("LSP: {} error", plugin.plugin_name),
                                theme::accent_red(),
                                format!("{err}\n(Click to retry)"),
                            ),
                            None => (
                                format!("LSP: {}", plugin.plugin_name),
                                theme::text_muted(),
                                format!("Click to start `{}`", plugin.command),
                            ),
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(lsp_label).size(11.5).color(lsp_color),
                                )
                                .frame(false),
                            )
                            .on_hover_text(lsp_tip)
                            .clicked()
                        {
                            let roots = self.workspace_roots_for_tab(tab, &plugin);
                            self.lsp_progress.retain(|(k, _), _| k != &lsp_key);
                            if let Some(LspServerSlot::Ready { client, .. }) =
                                self.lsp_servers.remove(&lsp_key)
                            {
                                self.rt.spawn(async move {
                                    client.shutdown().await;
                                });
                            } else {
                                self.lsp_servers.remove(&lsp_key);
                            }
                            self.reset_tabs_for_lsp_key(&lsp_key);
                            self.start_lsp_server(lsp_key.clone(), plugin, roots);
                        }

                        // Live LSP background progress indicator (`$/progress` workDoneProgress)
                        if let Some(prog) = self
                            .lsp_progress
                            .iter()
                            .filter(|((k, _), _)| k == &lsp_key)
                            .max_by_key(|(_, entry)| entry.updated_at)
                            .map(|(_, entry)| entry)
                        {
                            let mut label = format!("⟳ {}", prog.title);
                            if let Some(pct) = prog.percentage {
                                label.push_str(&format!(" {pct}%"));
                            } else if let Some(msg) = &prog.message {
                                let short: String = msg.chars().take(28).collect();
                                label.push_str(&format!(": {short}"));
                            }
                            let mut tip = prog.title.clone();
                            if let Some(msg) = &prog.message {
                                tip.push('\n');
                                tip.push_str(msg);
                            }
                            if let Some(pct) = prog.percentage {
                                tip.push_str(&format!(" ({pct}%)"));
                            }
                            ui.label(
                                RichText::new(label)
                                    .size(11.5)
                                    .color(theme::accent_amber()),
                            )
                            .on_hover_text(tip);
                        }
                    }

                    ui.label(
                        RichText::new("UTF-8")
                            .size(11.5)
                            .color(theme::text_secondary()),
                    );
                    ui.label(
                        RichText::new(indent_str)
                            .size(11.5)
                            .color(theme::text_secondary()),
                    );
                    ui.label(
                        RichText::new(format!("Ln {}, Col {}", pos.line + 1, pos.column + 1))
                            .size(11.5)
                            .color(theme::text_primary()),
                    );
                } else {
                    ui.label(
                        RichText::new("SweetEditor")
                            .size(11.5)
                            .color(theme::text_muted()),
                    );
                }

                if let Some((tab_idx, choice)) = status_select_grammar {
                    self.select_grammar_for_tab(tab_idx, choice);
                }
            });
        });
    }
}

impl eframe::App for YareApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let _ = crash::run_guarded("UI frame update", || {
            self.ui_inner(ui);
        });
        let new_reports = crash::take_pending_reports();
        if !new_reports.is_empty() {
            for r in new_reports {
                if self.crash_reports.len() >= 16 {
                    self.crash_reports.remove(0);
                }
                self.crash_reports.push(r);
            }
            self.crash_modal_open = true;
        }
        self.show_crash_report_modal(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown_lsp_scope(LspScope::Local);
        self.disconnect();
    }
}

impl YareApp {
    fn ui_inner(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.drain_events();
        self.sync_egui_theme_if_changed(&ctx);
        // Reflect live background transport upgrades (e.g. `⇄ Relay` -> `⚡ P2P`) in Status/Top Bar
        if let Some(backend) = &self.backend {
            let live_info = backend.connection_info();
            if self
                .connection_info
                .as_ref()
                .is_some_and(|prev| prev.label != live_info.label)
            {
                let upgraded_label = live_info.label.clone();
                self.connection_info = Some(live_info);
                self.relay_upgrade_poll_until = None;
                if upgraded_label.starts_with("⚡ P2P:") {
                    self.show_toast(
                        format!("Upgraded to Direct P2P QUIC ({upgraded_label})"),
                        false,
                    );
                }
            } else if let Some(deadline) = self.relay_upgrade_poll_until {
                if Instant::now() < deadline {
                    ctx.request_repaint_after(Duration::from_millis(250));
                } else {
                    self.relay_upgrade_poll_until = None;
                }
            }
        }
        self.handle_dropped_files(&ctx);
        self.refresh_debounced_syntax();
        self.sync_tabs_to_lsp();
        self.handle_global_shortcuts(&ctx);

        // Expire transient toast after 4 seconds
        if let Some(t) = &self.toast
            && t.created_at.elapsed() >= Duration::from_secs(4)
        {
            self.toast = None;
        }

        // 1. Integrated Custom Title / Menu Bar (32px frameless VS Code chrome)
        egui::Panel::top("yare_top_bar")
            .exact_size(32.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::bg_chrome())
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ui, |ui| {
                let active_tab_ref = self.active_tab.and_then(|i| self.tabs.get(i));
                let workspace_title = self.local_workspace.primary_root().map(|primary| {
                    let base = Path::new(primary)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(primary);
                    if self.local_workspace.folders.len() > 1 {
                        format!("{base} (+{})", self.local_workspace.folders.len() - 1)
                    } else {
                        base.to_string()
                    }
                });
                let can_open_file_as_ws = active_tab_ref
                    .is_some_and(|t| !matches!(t.source, TabSource::Untitled { .. }));
                if let Some(act) = show_top_bar(
                    ui,
                    self.connection_info.as_ref(),
                    self.connect_modal.connecting,
                    workspace_title.as_deref(),
                    !self.local_workspace.is_empty(),
                    &self.config.recent_workspaces,
                    can_open_file_as_ws,
                    active_tab_ref.is_some_and(|t| t.dirty),
                    active_tab_ref.is_some(),
                    self.sidebar_visible,
                    self.terminal_visible,
                    self.config.editor.wrap_lines,
                ) {
                    match act {
                        TopBarAction::NewUntitledFile => self.create_untitled_tab(),
                        TopBarAction::OpenLocalFile => self.spawn_file_dialog(DialogKind::OpenFile),
                        TopBarAction::OpenLocalFolder => {
                            self.spawn_file_dialog(DialogKind::OpenFolder)
                        }
                        TopBarAction::AddWorkspaceFolder => {
                            self.spawn_file_dialog(DialogKind::AddWorkspaceFolder)
                        }
                        TopBarAction::OpenCurrentFileAsWorkspace => {
                            self.open_active_file_as_workspace();
                        }
                        TopBarAction::OpenRecentWorkspace(ws) => {
                            self.open_local_folder(PathBuf::from(ws));
                        }
                        TopBarAction::ClearRecentWorkspaces => {
                            self.config.recent_workspaces.clear();
                            let _ = save_config(&self.config);
                        }
                        TopBarAction::CloseWorkspace => {
                            self.close_local_workspace();
                        }
                        TopBarAction::SaveActiveTab => {
                            if let Some(idx) = self.active_tab {
                                self.request_save_tab(idx);
                            }
                        }
                        TopBarAction::SaveAsActiveTab => {
                            if let Some(idx) = self.active_tab {
                                self.spawn_file_dialog(DialogKind::SaveAs { tab_index: idx });
                            }
                        }
                        TopBarAction::CloseActiveTab => {
                            if let Some(idx) = self.active_tab {
                                self.request_close_tab(idx);
                            }
                        }
                        TopBarAction::ToggleFind => {
                            self.find_bar.open = !self.find_bar.open;
                            self.find_bar.show_replace = false;
                            self.find_bar.request_focus = self.find_bar.open;
                        }
                        TopBarAction::ToggleReplace => {
                            self.find_bar.open = true;
                            self.find_bar.show_replace = true;
                            self.find_bar.request_focus = true;
                        }
                        TopBarAction::LspTriggerCompletion => {
                            if let Some(idx) = self.active_tab {
                                let pos = self.tabs[idx].editor.cursor_position();
                                self.request_lsp_completion(
                                    idx,
                                    pos.line.max(0) as usize,
                                    pos.column.max(0) as usize,
                                    None,
                                    true,
                                );
                            }
                        }
                        TopBarAction::LspHover => {
                            if let Some(idx) = self.active_tab {
                                let pos = self.tabs[idx].editor.cursor_position();
                                self.request_lsp_hover(
                                    idx,
                                    pos.line.max(0) as usize,
                                    pos.column.max(0) as usize,
                                    false,
                                );
                            }
                        }
                        TopBarAction::LspGotoDefinition => {
                            if let Some(idx) = self.active_tab {
                                let pos = self.tabs[idx].editor.cursor_position();
                                self.request_lsp_definition(
                                    idx,
                                    pos.line.max(0) as usize,
                                    pos.column.max(0) as usize,
                                );
                            }
                        }
                        TopBarAction::LspFormatDocument => {
                            if let Some(idx) = self.active_tab {
                                self.request_lsp_format(idx);
                            }
                        }
                        TopBarAction::ToggleSidebar => {
                            self.sidebar_visible = !self.sidebar_visible;
                        }
                        TopBarAction::ToggleTerminal => {
                            self.terminal_visible = !self.terminal_visible;
                        }
                        TopBarAction::ToggleWordWrap => {
                            self.toggle_word_wrap();
                        }
                        TopBarAction::OpenNewTerminal => {
                            let cwd = if self.remote_tree.root_dir.is_empty() {
                                None
                            } else {
                                Some(self.remote_tree.root_dir.clone())
                            };
                            self.spawn_terminal(cwd, None);
                        }
                        TopBarAction::OpenQuickRun => {
                            self.quick_run.open = true;
                            self.quick_run.request_focus = true;
                        }
                        TopBarAction::OpenConnectModal => self.connect_modal.open = true,
                        TopBarAction::Disconnect => self.disconnect(),
                        TopBarAction::ZoomIn => self.adjust_font_size(1.0),
                        TopBarAction::ZoomOut => self.adjust_font_size(-1.0),
                    }
                }
            });

        // 2. Bottom Status Bar (24px signature VS Code status bar)
        egui::Panel::bottom("yare_status_bar")
            .frame(
                egui::Frame::new()
                    .fill(theme::bg_chrome())
                    .inner_margin(egui::Margin::ZERO)
                    .stroke(Stroke::new(1.0, theme::border_subtle())),
            )
            .show(ui, |ui| {
                self.show_status_bar(ui);
            });

        // 3. Far-Left Activity Bar (46px VS Code icon rail)
        egui::Panel::left("yare_activity_bar")
            .resizable(false)
            .exact_size(46.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::bg_chrome())
                    .inner_margin(egui::Margin::ZERO)
                    .stroke(Stroke::new(1.0, theme::border_subtle())),
            )
            .show(ui, |ui| {
                let lsp_update_count = self.count_available_lsp_updates();
                if let Some(act) = show_activity_bar(
                    ui,
                    self.sidebar_visible,
                    self.sidebar_view,
                    self.find_bar.open,
                    self.connection_info.is_some(),
                    self.connect_modal.connecting,
                    self.terminal_visible,
                    self.settings_open,
                    lsp_update_count,
                ) {
                    match act {
                        ActivityBarAction::ToggleExplorer => {
                            if self.sidebar_visible && self.sidebar_view == SidebarView::Explorer {
                                self.sidebar_visible = false;
                            } else {
                                self.sidebar_visible = true;
                                self.sidebar_view = SidebarView::Explorer;
                            }
                        }
                        ActivityBarAction::TogglePlugins => {
                            if self.sidebar_visible && self.sidebar_view == SidebarView::Plugins {
                                self.sidebar_visible = false;
                            } else {
                                self.sidebar_visible = true;
                                self.sidebar_view = SidebarView::Plugins;
                            }
                        }
                        ActivityBarAction::OpenSearch => {
                            if self.active_tab.is_some() {
                                self.find_bar.open = !self.find_bar.open;
                                self.find_bar.request_focus = self.find_bar.open;
                            } else {
                                self.show_toast("Open a file first to search inside it", false);
                            }
                        }
                        ActivityBarAction::OpenRemoteModal => {
                            self.connect_modal.open = true;
                        }
                        ActivityBarAction::OpenQuickRun => {
                            if self.connection_info.is_some() {
                                self.quick_run.open = true;
                                self.quick_run.request_focus = true;
                            } else {
                                self.connect_modal.open = true;
                                self.show_toast(
                                    "Connect a remote host to run remote commands",
                                    false,
                                );
                            }
                        }
                        ActivityBarAction::ToggleTerminal => {
                            self.terminal_visible = !self.terminal_visible;
                        }
                        ActivityBarAction::ToggleSettings => {
                            self.settings_open = !self.settings_open;
                        }
                    }
                }
            });

        // 4. Primary Side Bar: Local/Remote File Explorer OR Extensions/Plugins
        if self.sidebar_visible {
            egui::Panel::left("yare_file_explorer")
                .resizable(true)
                .default_size(256.0)
                .size_range(170.0..=520.0)
                .frame(
                    egui::Frame::new()
                        .fill(theme::bg_sidebar())
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .stroke(Stroke::new(1.0, theme::border_subtle())),
                )
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width());
                    match self.sidebar_view {
                    SidebarView::Explorer => {
                        let mode = self.explorer_mode;
                        let remote_connected = self.connection_info.is_some();
                        let remote_label = self
                            .connection_info
                            .as_ref()
                            .map(|i| i.label.clone());
                        let has_local_root = !self.local_workspace.is_empty();
                        let ws_folders = match mode {
                            ExplorerMode::Local => self.local_workspace.folders.clone(),
                            ExplorerMode::Remote => self.remote_workspace.folders.clone(),
                        };
                        let active_tree = match mode {
                            ExplorerMode::Local => &mut self.local_tree,
                            ExplorerMode::Remote => &mut self.remote_tree,
                        };
                        if let Some(act) = show_file_tree(
                            ui,
                            active_tree,
                            mode,
                            remote_connected,
                            remote_label.as_deref(),
                            has_local_root,
                            &ws_folders,
                        ) {
                            self.handle_file_tree_action(act);
                        }
                    }
                    SidebarView::Plugins => {
                        let runtime_status = self.collect_plugin_runtime_status();
                        let remote_connected = self.connection_info.is_some();
                        let active_scope = if remote_connected {
                            LspScope::Remote
                        } else {
                            LspScope::Local
                        };
                        let binary_status: HashMap<String, LspBinaryStatus> = self
                            .lsp_binary_status
                            .iter()
                            .filter(|((scope, _), _)| *scope == active_scope)
                            .map(|((_, id), st)| (id.clone(), st.clone()))
                            .collect();
                        let active_theme_id = self.resolved_active_theme_id();
                        let target_env = self.active_target_env().clone();
                        let act = {
                            let wb = &mut self.wb;
                            show_plugins_panel(
                                ui,
                                &wb.plugins,
                                &runtime_status,
                                &binary_status,
                                &wb.lsp_upstream_status,
                                active_theme_id.as_deref(),
                                wb.plugins_dir.as_deref(),
                                remote_connected,
                                &target_env,
                                &wb.installing_lsp_plugins,
                                &mut wb.plugin_form,
                            )
                        };
                        if let Some(act) = act {
                            self.handle_plugins_panel_action(act);
                        }
                    }
                }
                });
        }

        // 5. Bottom Collapsible Panel: VS Code Problems + Remote PTY Terminal
        if self.terminal_visible {
            egui::Panel::bottom("yare_terminal_panel")
                .resizable(true)
                .default_size(220.0)
                .size_range(110.0..=520.0)
                .frame(
                    egui::Frame::new()
                        .fill(theme::bg_chrome())
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .stroke(Stroke::new(1.0, theme::border_subtle())),
                )
                .show(ui, |ui| {
                    let (errs, warns) = self.diagnostic_counts();
                    let total_probs = errs + warns;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        let prob_label = if total_probs > 0 {
                            format!("PROBLEMS ({total_probs})")
                        } else {
                            "PROBLEMS".to_string()
                        };
                        if panel_tab_button(
                            ui,
                            &prob_label,
                            self.bottom_panel_tab == BottomPanelTab::Problems,
                        ) {
                            self.bottom_panel_tab = BottomPanelTab::Problems;
                        }
                        let ref_label = if !self.references.is_empty() {
                            format!("REFERENCES ({})", self.references.len())
                        } else {
                            "REFERENCES".to_string()
                        };
                        if panel_tab_button(
                            ui,
                            &ref_label,
                            self.bottom_panel_tab == BottomPanelTab::References,
                        ) {
                            self.bottom_panel_tab = BottomPanelTab::References;
                        }
                        if panel_tab_button(
                            ui,
                            "TERMINAL",
                            self.bottom_panel_tab == BottomPanelTab::Terminal,
                        ) {
                            self.bottom_panel_tab = BottomPanelTab::Terminal;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("×")
                                            .size(14.0)
                                            .color(theme::text_secondary()),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Hide Panel (Ctrl+`)")
                                .clicked()
                            {
                                self.terminal_visible = false;
                            }
                        });
                    });
                    let sep = ui.available_rect_before_wrap();
                    ui.painter().line_segment(
                        [Pos2::new(sep.min.x, sep.min.y), Pos2::new(sep.max.x, sep.min.y)],
                        Stroke::new(1.0, theme::border_subtle()),
                    );
                    ui.add_space(3.0);

                    match self.bottom_panel_tab {
                        BottomPanelTab::Problems => {
                            let problems = self.collect_problem_entries();
                            if let Some(jump) = show_problems_panel(ui, &problems) {
                                self.jump_to_location(
                                    jump.path,
                                    jump.is_remote,
                                    jump.line,
                                    jump.column,
                                );
                            }
                        }
                        BottomPanelTab::References => {
                            if let Some(jump) =
                                show_references_panel(ui, &self.references_title, &self.references)
                            {
                                self.jump_to_location(
                                    jump.path,
                                    jump.is_remote,
                                    jump.line,
                                    jump.column,
                                );
                            }
                        }
                        BottomPanelTab::Terminal => {
                            let request_terminal_focus = self.active_terminal.is_some()
                                && std::mem::take(&mut self.pending_terminal_focus);
                            let term_focus_id = self.terminal_focus_id;
                            let act = {
                                let wb = &mut self.wb;
                                show_terminal_panel(
                                    ui,
                                    &mut wb.terminals,
                                    wb.active_terminal,
                                    wb.connection_info.is_some(),
                                    term_focus_id,
                                    request_terminal_focus,
                                )
                            };
                            if let Some(act) = act {
                                match act {
                                    TerminalPanelAction::NewTerminal => {
                                        let cwd = if self.remote_tree.root_dir.is_empty() {
                                            None
                                        } else {
                                            Some(self.remote_tree.root_dir.clone())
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
                                                self.active_terminal =
                                                    Some(idx.min(self.terminals.len() - 1));
                                            }
                                        }
                                    }
                                    TerminalPanelAction::HidePanel => {
                                        self.terminal_visible = false;
                                    }
                                }
                            }
                        }
                    }
                });
        }

        // 6. Central Panel: VS Code Tab Bar + Breadcrumb + SweetEditor Canvas (or Welcome Page)
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::bg_editor()))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;

                if let Some(tab_action) = show_tab_bar(ui, &self.tabs, self.active_tab) {
                    match tab_action {
                        TabBarAction::Select(idx) => {
                            self.extension_detail = None;
                            self.active_tab = Some(idx);
                            self.pending_editor_focus = true;
                        }
                        TabBarAction::Close(idx) => {
                            self.request_close_tab(idx);
                        }
                        TabBarAction::NewUntitled => {
                            self.extension_detail = None;
                            self.create_untitled_tab();
                        }
                    }
                }

                if self.extension_detail.is_some() {
                    let runtime_map = self.collect_plugin_runtime_status();
                    let active_theme_id = self.resolved_active_theme_id();
                    let remote_label = self.connection_info.as_ref().map(|i| i.label.clone());
                    let detail_action = if let Some(mut st) = self.extension_detail.take() {
                        let installed = self
                            .plugins
                            .plugins()
                            .iter()
                            .find(|p| p.manifest.id.eq_ignore_ascii_case(&st.extension_id));
                        let rt_status = installed
                            .and_then(|p| runtime_map.get(&p.manifest.id));
                        let is_installing = self
                            .plugin_form
                            .installing_ids
                            .contains(&st.extension_id.to_ascii_lowercase());
                        let is_installing_lsp = installed
                            .is_some_and(|p| self.installing_lsp_plugins.contains(&p.manifest.id));
                        let target_env = self.active_target_env().clone();
                        let active_scope = if self.connection_info.is_some() {
                            LspScope::Remote
                        } else {
                            LspScope::Local
                        };
                        let binary_status = installed.and_then(|p| {
                            self.lsp_binary_status
                                .get(&(active_scope, p.manifest.id.clone()))
                        });
                        let upstream_status = installed
                            .and_then(|p| self.lsp_upstream_status.get(&p.manifest.id));
                        let act = show_extension_detail(
                            ui,
                            &mut st,
                            installed,
                            rt_status,
                            active_theme_id.as_deref(),
                            remote_label.as_deref(),
                            &target_env,
                            binary_status,
                            upstream_status,
                            self.config.auto_check_lsp_updates,
                            is_installing,
                            is_installing_lsp,
                        );
                        self.extension_detail = Some(st);
                        act
                    } else {
                        None
                    };
                    if let Some(act) = detail_action {
                        self.handle_extension_detail_action(act);
                    }
                } else if let Some(active_idx) = self.active_tab.filter(|&i| i < self.tabs.len()) {
                    let font_size = self.config.editor.font_size;
                    let wrap_lines = self.config.editor.wrap_lines;
                    let remote_label = self
                        .connection_info
                        .as_ref()
                        .map(|i| i.label.clone());
                    let trigger_chars = self
                        .ready_lsp_client(&self.tabs[active_idx])
                        .map(|(_, _, c)| c.trigger_characters().to_vec())
                        .unwrap_or_default();
                    let request_editor_focus = std::mem::take(&mut self.pending_editor_focus);
                    let editor_focus_id = self.editor_focus_id;
                    let ev_out = {
                        let wb = &mut self.wb;
                        show_editor_view(
                            ui,
                            &mut wb.tabs[active_idx],
                            &mut wb.find_bar,
                            &mut wb.completion,
                            &mut wb.hover,
                            &trigger_chars,
                            font_size,
                            wrap_lines,
                            remote_label.as_deref(),
                            editor_focus_id,
                            request_editor_focus,
                        )
                    };
                    self.last_editor_canvas_rect = ev_out.canvas_rect;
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
                    if ev_out.toggle_wrap {
                        self.toggle_word_wrap();
                    }
                    if let Some((line, col, trig, is_manual)) = ev_out.request_completion {
                        self.request_lsp_completion(active_idx, line, col, trig, is_manual);
                    }
                    if let Some(item) = ev_out.accept_completion {
                        self.apply_completion_item(active_idx, item);
                    }
                    if let Some((line, col, from_mouse)) = ev_out.request_hover {
                        self.request_lsp_hover(active_idx, line, col, from_mouse);
                    }
                    if let Some((line, col)) = ev_out.request_definition {
                        self.request_lsp_definition(active_idx, line, col);
                    }
                    if let Some((line, col)) = ev_out.request_references {
                        self.request_lsp_references(active_idx, line, col);
                    }
                    if let Some((line, col)) = ev_out.request_implementation {
                        self.request_lsp_implementation(active_idx, line, col);
                    }
                    if let Some((line, col)) = ev_out.request_type_definition {
                        self.request_lsp_type_definition(active_idx, line, col);
                    }
                    if ev_out.dismiss_signature_help {
                        self.signature_help.open = false;
                    }
                    if let Some((line, col, trig, is_retrigger)) = ev_out.request_signature_help {
                        self.request_lsp_signature_help(active_idx, line, col, trig, is_retrigger);
                    }
                    if let Some((line, col)) = ev_out.request_code_action {
                        self.request_lsp_code_actions(active_idx, line, col);
                    }
                    if let Some((line, col)) = ev_out.request_rename {
                        self.request_lsp_prepare_rename(active_idx, line, col);
                    }
                    if ev_out.request_document_symbols {
                        self.request_lsp_document_symbols(active_idx);
                    }
                    if ev_out.request_workspace_symbols {
                        self.open_workspace_symbols();
                    }
                    if let Some((line, col)) = ev_out.request_call_hierarchy {
                        self.request_lsp_call_hierarchy(active_idx, line, col);
                    }
                    if ev_out.expand_selection {
                        self.expand_selection_for_tab(active_idx);
                    }
                    if ev_out.shrink_selection {
                        self.shrink_selection_for_tab(active_idx);
                    }
                    if let Some((line, col, ch)) = ev_out.typed_char {
                        self.maybe_request_on_type_format(active_idx, line, col, ch);
                    }
                    if let Some(target) = ev_out.open_link_target {
                        self.open_document_link_target(active_idx, target);
                    }
                    if let Some(cmd_id) = ev_out.click_codelens_id {
                        self.handle_codelens_click(active_idx, cmd_id);
                    }
                    if ev_out.request_format {
                        self.request_lsp_format(active_idx);
                    }
                    if let Some(choice) = ev_out.select_grammar {
                        self.select_grammar_for_tab(active_idx, choice);
                    }
                    self.poll_document_highlights(active_idx);
                    self.poll_viewport_lsp_enhancements(active_idx);
                    // Phase 3: Real-time incremental SweetLine highlighting & viewport budget advance
                    self.refresh_sweetline_for_tab(active_idx);
                } else {
                    self.show_welcome_screen(ui);
                }
            });

        // 7. Modals & Popovers
        let connect_act = {
            let wb = &mut self.wb;
            show_connect_modal(
                &ctx,
                &mut wb.connect_modal,
                &wb.config.hosts,
                &wb.ssh_config_hosts,
            )
        };
        if let Some(act) = connect_act {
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
                    let count = self.ssh_config_hosts.len();
                    self.show_toast(
                        format!("Loaded {count} host(s) from ~/.ssh/config"),
                        false,
                    );
                }
            }
        }

        let active_tab_ref = self.active_tab.and_then(|i| self.tabs.get(i));
        let active_file = active_tab_ref
            .filter(|t| t.source.is_remote())
            .map(|t| t.path.clone());
        let active_lang = active_tab_ref.and_then(|t| t.language_id.as_deref());
        let target_os = self.active_target_env().os;
        let plugin_tasks = self.plugins.tasks_for_language(active_lang, Some(target_os));
        let root_dir = self.remote_tree.root_dir.clone();
        let quick_run_act = {
            let wb = &mut self.wb;
            show_quick_run_modal(
                &ctx,
                &mut wb.quick_run,
                &plugin_tasks,
                &wb.config.quick_run,
                active_file.as_deref(),
                &root_dir,
            )
        };
        if let Some(QuickRunAction::RunCommand(cmd)) = quick_run_act {
            self.run_command_in_terminal(cmd);
        }

        // LSP Floating Overlays: Signature Help, Code Actions, Rename Modal, Symbol Outline
        if let Some(active_idx) = self.active_tab.filter(|&i| i < self.tabs.len()) {
            let canvas = self.last_editor_canvas_rect;
            if canvas.is_positive() {
                if self.signature_help.open && self.signature_help.tab_path == self.tabs[active_idx].path {
                    let (cx, cy, _) = self.tabs[active_idx].editor.cursor_rect();
                    let anchor = Pos2::new(
                        (canvas.min.x + cx).clamp(canvas.min.x + 8.0, (canvas.max.x - 420.0).max(canvas.min.x)),
                        (canvas.min.y + cy - 6.0).max(canvas.min.y + 44.0),
                    );
                    show_signature_help_popup(&ctx, anchor, &mut self.signature_help);
                }
                if self.code_action.open && self.code_action.tab_path == self.tabs[active_idx].path {
                    let (cx, cy, ch) = self.tabs[active_idx].editor.cursor_rect();
                    let anchor = Pos2::new(
                        (canvas.min.x + cx).clamp(canvas.min.x + 8.0, (canvas.max.x - 320.0).max(canvas.min.x)),
                        canvas.min.y + cy + ch.max(18.0) + 4.0,
                    );
                    if let Some(chosen) = show_code_action_popup(&ctx, anchor, &mut self.code_action) {
                        self.execute_code_action(active_idx, chosen);
                    }
                }
            }
            if let Some(new_name) = show_rename_modal(&ctx, &mut self.rename_modal) {
                self.submit_lsp_rename(new_name);
            }
            if self.symbol_outline.open
                && self.symbol_outline.tab_path == self.tabs[active_idx].path
                && let Some((line, col)) = show_symbol_outline_modal(&ctx, &mut self.symbol_outline)
            {
                self.goto_symbol_in_active_tab(line, col);
                self.pending_editor_focus = true;
            }
        }

        if self.workspace_symbol.open {
            if let Some(changed_at) = self.workspace_symbol.query_changed_at {
                if changed_at.elapsed() >= Duration::from_millis(140) {
                    self.workspace_symbol.query_changed_at = None;
                    if let Some(scope) = self.workspace_symbol.scope
                        && self.workspace_symbol.query != self.workspace_symbol.last_queried
                    {
                        let q = self.workspace_symbol.query.clone();
                        self.dispatch_workspace_symbol_query(scope, q);
                    }
                } else {
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
            if let Some(act) = show_workspace_symbol_modal(&ctx, &mut self.workspace_symbol) {
                match act {
                    WorkspaceSymbolAction::QueryChanged => {
                        ctx.request_repaint_after(Duration::from_millis(150));
                    }
                    WorkspaceSymbolAction::Jump(sym) => {
                        let is_remote = self.workspace_symbol.scope == Some(LspScope::Remote);
                        let path = uri_to_path(&sym.location.uri, is_remote);
                        self.jump_to_location(
                            path,
                            is_remote,
                            sym.location.range.start.line as usize,
                            sym.location.range.start.character as usize,
                        );
                    }
                }
            }
        }

        if self.call_hierarchy.open
            && let Some(act) = show_call_hierarchy_modal(&ctx, &mut self.call_hierarchy)
            && let Some(scope) = self.call_hierarchy.scope
        {
            match act {
                CallHierarchyAction::SwitchDirection(dir) => {
                    if let Some(root) = self.call_hierarchy.root.clone() {
                        self.query_call_hierarchy_calls(scope, root, dir);
                    }
                }
                CallHierarchyAction::FocusItem(item) => {
                    let dir = self.call_hierarchy.direction;
                    self.query_call_hierarchy_calls(scope, item, dir);
                }
                CallHierarchyAction::Jump(item, range) => {
                    let is_remote = scope == LspScope::Remote;
                    let path = uri_to_path(&item.uri, is_remote);
                    self.jump_to_location(
                        path,
                        is_remote,
                        range.start.line as usize,
                        range.start.character as usize,
                    );
                }
            }
        }

        self.show_settings_window(&ctx);
        self.show_path_prompt_dialog(&ctx);
        self.show_unsaved_close_dialog(&ctx);
        handle_frameless_window_frame(&ctx);
    }

    fn show_crash_report_modal(&mut self, ctx: &egui::Context) {
        if !self.crash_modal_open || self.crash_reports.is_empty() {
            return;
        }
        let Some(latest) = self.crash_reports.last().cloned() else {
            return;
        };
        let total = self.crash_reports.len();
        let mut keep_open = self.crash_modal_open;
        let mut copy_clicked = false;
        let mut open_log_dir = None;
        let mut clear_clicked = false;

        Window::new("⚠ Error Captured — yare Diagnostics")
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(660.0, 440.0))
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "yare caught an internal panic and kept running ({total} captured in this session). Copy the report below to diagnose the bug:"
                    ))
                    .size(12.0)
                    .color(theme::accent_amber()),
                );
                ui.add_space(6.0);

                egui::Frame::new()
                    .fill(theme::bg_elevated())
                    .stroke(Stroke::new(1.0, theme::accent_red()))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        if let Some(ref c) = latest.context {
                            ui.label(
                                RichText::new(format!("Context: {c}"))
                                    .size(11.5)
                                    .color(theme::text_secondary()),
                            );
                        }
                        ui.label(
                            RichText::new(format!(
                                "Location: {}  (thread: {})",
                                latest.location, latest.thread
                            ))
                            .monospace()
                            .size(11.5)
                            .color(theme::accent_cyan()),
                        );
                        ui.label(
                            RichText::new(format!("Error: {}", latest.message))
                                .monospace()
                                .size(12.0)
                                .strong()
                                .color(theme::accent_red()),
                        );
                        if let Some(ref log_path) = latest.log_path {
                            ui.label(
                                RichText::new(format!("Saved to: {}", log_path.display()))
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::text_muted()),
                            );
                        }
                    });

                ui.add_space(8.0);
                ui.label(
                    RichText::new("Backtrace")
                        .size(11.5)
                        .strong()
                        .color(theme::text_secondary()),
                );
                egui::ScrollArea::both()
                    .max_height(210.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut bt = latest.backtrace.clone();
                        ui.add(
                            egui::TextEdit::multiline(&mut bt)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY)
                                .interactive(false),
                        );
                    });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Copy Full Report")
                                    .size(12.0)
                                    .color(theme::text_on_accent()),
                            )
                            .fill(theme::accent_blue()),
                        )
                        .clicked()
                    {
                        copy_clicked = true;
                    }
                    if let Some(ref log_path) = latest.log_path
                        && let Some(dir) = log_path.parent()
                        && ui.button("Open Crash Log Folder").clicked()
                    {
                        open_log_dir = Some(dir.to_path_buf());
                    }
                    if ui.button("Dismiss").clicked() {
                        clear_clicked = true;
                    }
                });
            });

        if copy_clicked {
            ctx.copy_text(latest.full_text);
            self.show_toast("Copied full crash report to clipboard", false);
        }
        if let Some(dir) = open_log_dir {
            open_directory_in_os(&dir);
        }
        if clear_clicked || !keep_open {
            self.crash_modal_open = false;
            self.crash_reports.clear();
        }
    }

    fn show_welcome_screen(&mut self, ui: &mut egui::Ui) {
        let mut open_new = false;
        let mut open_file = false;
        let mut open_folder = false;
        let mut open_remote = false;
        let mut open_recent: Option<String> = None;
        let recent_list = self.config.recent_workspaces.clone();

        egui::ScrollArea::vertical().show(ui, |ui| {
            let left_pad = ((ui.available_width() - 640.0) * 0.5).max(36.0);
            ui.add_space(48.0);
            ui.horizontal(|ui| {
                ui.add_space(left_pad);
                ui.vertical(|ui| {
                    ui.set_max_width(640.0);

                    ui.label(
                        RichText::new("yare")
                            .size(34.0)
                            .color(theme::text_bright()),
                    );
                    ui.label(
                        RichText::new("Fast native text & remote code editor")
                            .size(15.0)
                            .color(theme::text_secondary()),
                    );
                    ui.add_space(28.0);

                    ui.columns(2, |cols| {
                        // Left column: Start actions (VS Code Get Started style)
                        cols[0].label(
                            RichText::new("Start")
                                .size(15.5)
                                .color(theme::text_primary()),
                        );
                        cols[0].add_space(8.0);

                        if welcome_link(&mut cols[0], "New Text File...", "Ctrl+N", theme::accent_blue()) {
                            open_new = true;
                        }
                        if welcome_link(&mut cols[0], "Open Local File...", "Ctrl+O", theme::accent_blue()) {
                            open_file = true;
                        }
                        if welcome_link(
                            &mut cols[0],
                            "Open Local Folder...",
                            "Ctrl+Shift+O",
                            theme::accent_blue(),
                        ) {
                            open_folder = true;
                        }
                        cols[0].add_space(6.0);
                        if welcome_link(
                            &mut cols[0],
                            "Connect Remote Host (SSH / Relay)...",
                            "",
                            theme::accent_cyan(),
                        ) {
                            open_remote = true;
                        }

                        if !recent_list.is_empty() {
                            cols[0].add_space(16.0);
                            cols[0].label(
                                RichText::new("Recent Workspaces")
                                    .size(14.0)
                                    .color(theme::text_primary()),
                            );
                            cols[0].add_space(6.0);
                            for ws in recent_list.iter().take(5) {
                                let name = Path::new(ws)
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(ws.as_str());
                                if cols[0]
                                    .add(
                                        egui::Button::new(
                                            RichText::new(name)
                                                .size(12.5)
                                                .color(theme::accent_blue()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text(ws)
                                    .clicked()
                                {
                                    open_recent = Some(ws.clone());
                                }
                            }
                        }

                        // Right column: Shortcuts & Saved Hosts
                        cols[1].label(
                            RichText::new("Shortcuts")
                                .size(15.5)
                                .color(theme::text_primary()),
                        );
                        cols[1].add_space(8.0);

                        for (desc, keys) in [
                            ("Save File", "Ctrl+S"),
                            ("LSP Completion", "Ctrl+Space"),
                            ("Go to Definition", "F12 / Ctrl+Click"),
                            ("Hover / Diagnostics", "Ctrl+K"),
                            ("Format Document", "Shift+Alt+F"),
                            ("Find / Replace", "Ctrl+F / Ctrl+H"),
                            ("Toggle Side Bar / Panel", "Ctrl+B / Ctrl+`"),
                        ] {
                            cols[1].horizontal(|ui| {
                                ui.label(
                                    RichText::new(desc)
                                        .size(12.5)
                                        .color(theme::text_secondary()),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        egui::Frame::new()
                                            .fill(theme::bg_elevated())
                                            .stroke(Stroke::new(1.0, theme::border_strong()))
                                            .corner_radius(CornerRadius::same(3))
                                            .inner_margin(egui::Margin::symmetric(6, 1))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(keys)
                                                        .monospace()
                                                        .size(11.0)
                                                        .color(theme::text_primary()),
                                                );
                                            });
                                    },
                                );
                            });
                            cols[1].add_space(4.0);
                        }
                    });

                    ui.add_space(28.0);
                    egui::Frame::new()
                        .fill(theme::bg_elevated())
                        .stroke(Stroke::new(1.0, theme::border_subtle()))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Tip: Drag & drop any file, folder, or .yare / .vsix package into this window — or press Ctrl+Shift+X to install SweetLine / TextMate grammars, themes, and snippets.")
                                    .size(12.0)
                                    .color(theme::text_secondary()),
                            );
                        });
                });
            });
        });

        if open_new {
            self.create_untitled_tab();
        }
        if open_file {
            self.spawn_file_dialog(DialogKind::OpenFile);
        }
        if open_folder {
            self.spawn_file_dialog(DialogKind::OpenFolder);
        }
        if open_remote {
            self.connect_modal.open = true;
        }
        if let Some(ws) = open_recent {
            self.open_local_folder(PathBuf::from(ws));
        }
    }
}

/// Walks remote ancestor directories via `RemoteBackend::stat` (zero local cache) looking for
/// plugin-declared `root_markers` in priority order.
fn welcome_link(ui: &mut egui::Ui, label: &str, shortcut: &str, color: Color32) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        if ui
            .add(egui::Button::new(RichText::new(label).size(13.0).color(color)).frame(false))
            .clicked()
        {
            clicked = true;
        }
        if !shortcut.is_empty() {
            ui.label(
                RichText::new(shortcut)
                    .size(11.5)
                    .color(theme::text_muted()),
            );
        }
    });
    ui.add_space(3.0);
    clicked
}

fn panel_tab_button(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let resp = ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(11.0)
                .color(if active {
                    theme::text_bright()
                } else {
                    theme::text_secondary()
                }),
        )
        .frame(false),
    );
    if active {
        ui.painter().line_segment(
            [
                Pos2::new(resp.rect.min.x, resp.rect.max.y + 2.0),
                Pos2::new(resp.rect.max.x, resp.rect.max.y + 2.0),
            ],
            Stroke::new(1.5, theme::accent_blue()),
        );
    }
    resp.clicked()
}

fn handle_frameless_window_frame(ctx: &egui::Context) {
    let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if is_maximized {
        return;
    }

    let rect = ctx.viewport_rect();
    // Subtle 1px outer frame so a pure-black floating window keeps crisp edges against dark desktops
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        Id::unique("yare_frameless_outer_border"),
    ));
    painter.rect_stroke(
        rect.shrink(0.5),
        0.0,
        Stroke::new(1.0, theme::border_strong()),
        egui::StrokeKind::Inside,
    );

    if ctx.egui_is_using_pointer() {
        return;
    }

    let (hover_pos, primary_pressed) =
        ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed()));
    let Some(pos) = hover_pos else {
        return;
    };

    const EDGE: f32 = 4.0;
    const CORNER: f32 = 10.0;

    let on_left = pos.x <= rect.min.x + EDGE;
    let on_right = pos.x >= rect.max.x - EDGE;
    let on_top = pos.y <= rect.min.y + EDGE;
    let on_bottom = pos.y >= rect.max.y - EDGE;

    let near_left = pos.x <= rect.min.x + CORNER;
    let near_right = pos.x >= rect.max.x - CORNER;
    let near_top = pos.y <= rect.min.y + CORNER;
    let near_bottom = pos.y >= rect.max.y - CORNER;

    let dir = if (on_left && near_top) || (on_top && near_left) {
        Some(egui::ResizeDirection::NorthWest)
    } else if (on_right && near_top) || (on_top && near_right) {
        Some(egui::ResizeDirection::NorthEast)
    } else if (on_left && near_bottom) || (on_bottom && near_left) {
        Some(egui::ResizeDirection::SouthWest)
    } else if (on_right && near_bottom) || (on_bottom && near_right) {
        Some(egui::ResizeDirection::SouthEast)
    } else if on_left {
        Some(egui::ResizeDirection::West)
    } else if on_right {
        Some(egui::ResizeDirection::East)
    } else if on_top {
        Some(egui::ResizeDirection::North)
    } else if on_bottom {
        Some(egui::ResizeDirection::South)
    } else {
        None
    };

    if let Some(dir) = dir {
        let icon = match dir {
            egui::ResizeDirection::North | egui::ResizeDirection::South => {
                egui::CursorIcon::ResizeVertical
            }
            egui::ResizeDirection::East | egui::ResizeDirection::West => {
                egui::CursorIcon::ResizeHorizontal
            }
            egui::ResizeDirection::NorthWest | egui::ResizeDirection::SouthEast => {
                egui::CursorIcon::ResizeNwSe
            }
            egui::ResizeDirection::NorthEast | egui::ResizeDirection::SouthWest => {
                egui::CursorIcon::ResizeNeSw
            }
        };
        ctx.set_cursor_icon(icon);
        if primary_pressed {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

