use egui::{Align2, RichText, Window};
use yare_remote::{EntryKind, RemoteEntry, join_remote_path, parent_remote_path};

use crate::state::{FileTreeState, FsDialogState};
use crate::ui::theme;

pub enum FileTreeAction {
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

pub fn show_file_tree(
    ui: &mut egui::Ui,
    state: &mut FileTreeState,
    connected: bool,
) -> Option<FileTreeAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("REMOTE EXPLORER")
                .strong()
                .size(11.5)
                .color(theme::TEXT_SECONDARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if connected {
                if ui
                    .small_button("↻")
                    .on_hover_text("Refresh root directory")
                    .clicked()
                {
                    action = Some(FileTreeAction::RefreshDir(state.root_dir.clone()));
                }
                if ui
                    .small_button("+Dir")
                    .on_hover_text("New directory in root")
                    .clicked()
                {
                    state.pending_dialog = Some(FsDialogState::NewDir {
                        parent_dir: state.root_dir.clone(),
                        name: String::new(),
                    });
                }
                if ui
                    .small_button("+File")
                    .on_hover_text("New file in root")
                    .clicked()
                {
                    state.pending_dialog = Some(FsDialogState::NewFile {
                        parent_dir: state.root_dir.clone(),
                        name: String::new(),
                    });
                }
            }
        });
    });

    if !connected {
        ui.add_space(16.0);
        ui.label(
            RichText::new("Connect to a remote SSH host to browse files without local copies.")
                .size(12.0)
                .color(theme::TEXT_MUTED),
        );
        return None;
    }

    // Root directory switcher bar
    ui.horizontal(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(&mut state.root_input)
                .desired_width(ui.available_width() - 44.0)
                .font(egui::TextStyle::Monospace),
        );
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.small_button("Go").clicked() || enter) && !state.root_input.trim().is_empty() {
            action = Some(FileTreeAction::ChangeRoot(
                state.root_input.trim().to_string(),
            ));
        }
    });

    ui.separator();

    let root = state.root_dir.clone();
    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            render_dir_children(ui, state, &root, 0, &mut action);
        });

    // Handle modal dialog for New File / New Dir / Rename / Delete
    if let Some(dialog_action) = show_fs_dialog(ui.ctx(), state) {
        action = Some(dialog_action);
    }

    action
}

fn render_dir_children(
    ui: &mut egui::Ui,
    state: &mut FileTreeState,
    dir_path: &str,
    depth: usize,
    action: &mut Option<FileTreeAction>,
) {
    if state.loading.contains(dir_path) {
        ui.horizontal(|ui| {
            ui.add_space((depth as f32) * 14.0 + 16.0);
            ui.label(
                RichText::new("Loading...")
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
            );
        });
        return;
    }

    let entries = match state.children.get(dir_path) {
        Some(list) => list.clone(),
        None => return,
    };

    if entries.is_empty() && depth == 0 {
        ui.label(
            RichText::new("(empty directory)")
                .size(12.0)
                .color(theme::TEXT_MUTED),
        );
        return;
    }

    for entry in entries {
        let is_dir = entry.kind == EntryKind::Directory;
        let is_expanded = state.expanded.contains(&entry.path);
        let is_selected = state.selected_path.as_deref() == Some(entry.path.as_str());

        let indent = (depth as f32) * 14.0;
        let prefix = if is_dir {
            if is_expanded { "▾ " } else { "▸ " }
        } else {
            "  "
        };

        let text_color = if is_dir {
            theme::ACCENT_BLUE
        } else if entry.kind == EntryKind::Symlink {
            theme::ACCENT_CYAN
        } else {
            theme::TEXT_PRIMARY
        };

        ui.horizontal(|ui| {
            ui.add_space(indent);
            let resp = ui.selectable_label(
                is_selected,
                RichText::new(format!("{prefix}{}", entry.name))
                    .size(13.0)
                    .color(text_color),
            );

            if resp.clicked() {
                state.selected_path = Some(entry.path.clone());
                if is_dir {
                    if is_expanded {
                        state.expanded.remove(&entry.path);
                    } else {
                        state.expanded.insert(entry.path.clone());
                        if !state.children.contains_key(&entry.path) {
                            *action = Some(FileTreeAction::ExpandDir(entry.path.clone()));
                        }
                    }
                } else {
                    *action = Some(FileTreeAction::OpenFile(entry.clone()));
                }
            }

            resp.context_menu(|ui| {
                if is_dir {
                    if ui.button("Refresh").clicked() {
                        *action = Some(FileTreeAction::RefreshDir(entry.path.clone()));
                        ui.close();
                    }
                    if ui.button("New File Here...").clicked() {
                        state.pending_dialog = Some(FsDialogState::NewFile {
                            parent_dir: entry.path.clone(),
                            name: String::new(),
                        });
                        ui.close();
                    }
                    if ui.button("New Folder Here...").clicked() {
                        state.pending_dialog = Some(FsDialogState::NewDir {
                            parent_dir: entry.path.clone(),
                            name: String::new(),
                        });
                        ui.close();
                    }
                    if ui.button("Open Terminal Here").clicked() {
                        *action = Some(FileTreeAction::OpenTerminalInDir(entry.path.clone()));
                        ui.close();
                    }
                    ui.separator();
                } else {
                    if ui.button("Open").clicked() {
                        *action = Some(FileTreeAction::OpenFile(entry.clone()));
                        ui.close();
                    }
                }
                if ui.button("Copy Remote Path").clicked() {
                    ui.ctx().copy_text(entry.path.clone());
                    ui.close();
                }
                if ui.button("Rename...").clicked() {
                    state.pending_dialog = Some(FsDialogState::Rename {
                        old_path: entry.path.clone(),
                        new_name: entry.name.clone(),
                    });
                    ui.close();
                }
                if ui
                    .button(RichText::new("Delete...").color(theme::ACCENT_RED))
                    .clicked()
                {
                    state.pending_dialog = Some(FsDialogState::ConfirmDelete {
                        entry: entry.clone(),
                    });
                    ui.close();
                }
            });
        });

        if is_dir && is_expanded {
            render_dir_children(ui, state, &entry.path, depth + 1, action);
        }
    }
}

fn show_fs_dialog(ctx: &egui::Context, state: &mut FileTreeState) -> Option<FileTreeAction> {
    let mut dialog = state.pending_dialog.take()?;
    let mut action = None;
    let mut close = false;

    match &mut dialog {
        FsDialogState::NewFile { parent_dir, name } => {
            Window::new("New Remote File")
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("Directory: {parent_dir}"))
                            .size(11.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                    let edit = ui.text_edit_singleline(name);
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        if (ui.button("Create").clicked() || enter) && !name.trim().is_empty() {
                            let full = join_remote_path(parent_dir, name.trim());
                            action = Some(FileTreeAction::CreateFile {
                                parent_dir: parent_dir.clone(),
                                path: full,
                            });
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
        FsDialogState::NewDir { parent_dir, name } => {
            Window::new("New Remote Directory")
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("Parent: {parent_dir}"))
                            .size(11.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                    let edit = ui.text_edit_singleline(name);
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        if (ui.button("Create").clicked() || enter) && !name.trim().is_empty() {
                            let full = join_remote_path(parent_dir, name.trim());
                            action = Some(FileTreeAction::CreateDir {
                                parent_dir: parent_dir.clone(),
                                path: full,
                            });
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
        FsDialogState::Rename { old_path, new_name } => {
            Window::new("Rename Remote Path")
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("Current: {old_path}"))
                            .size(11.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                    let edit = ui.text_edit_singleline(new_name);
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        if (ui.button("Rename").clicked() || enter) && !new_name.trim().is_empty() {
                            let parent = parent_remote_path(old_path);
                            let new_path = join_remote_path(&parent, new_name.trim());
                            action = Some(FileTreeAction::Rename {
                                old_path: old_path.clone(),
                                new_path,
                            });
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
        FsDialogState::ConfirmDelete { entry } => {
            Window::new("Delete Remote Entry")
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(format!("Delete `{}` on remote host?", entry.path));
                    ui.horizontal(|ui| {
                        if ui
                            .button(RichText::new("Delete").color(theme::ACCENT_RED))
                            .clicked()
                        {
                            action = Some(FileTreeAction::Delete(entry.clone()));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
    }

    if !close {
        state.pending_dialog = Some(dialog);
    }

    action
}
