use std::path::Path;

use egui::{Align2, Pos2, RichText, Sense, Stroke, Vec2, Window};
use yare_remote::{EntryKind, RemoteEntry, join_remote_path, parent_remote_path};

use crate::local_fs::{join_local_path, parent_local_path};
use crate::state::{ExplorerMode, FileTreeState, FsDialogState};
use crate::ui::theme;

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

#[allow(clippy::too_many_arguments)]
pub fn show_file_tree(
    ui: &mut egui::Ui,
    state: &mut FileTreeState,
    mode: ExplorerMode,
    remote_connected: bool,
    remote_label: Option<&str>,
    has_local_root: bool,
    workspace_folders: &[String],
) -> Option<FileTreeAction> {
    let mut action = None;

    // Top EXPLORER header bar (allocated strictly within available width so sidebar never drifts)
    let header_w = ui.available_width().max(60.0);
    ui.allocate_ui_with_layout(
        Vec2::new(header_w, 20.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let has_workspace = !state.root_dir.is_empty();
            if has_workspace {
                if small_icon_btn(ui, "↻", "Refresh Explorer") {
                    action = Some(FileTreeAction::RefreshDir(state.root_dir.clone()));
                }
                if small_icon_btn(ui, "+D", "New Folder") {
                    state.pending_dialog = Some(FsDialogState::NewDir {
                        parent_dir: state.root_dir.clone(),
                        name: String::new(),
                    });
                }
                if small_icon_btn(ui, "+F", "New File") {
                    state.pending_dialog = Some(FsDialogState::NewFile {
                        parent_dir: state.root_dir.clone(),
                        name: String::new(),
                    });
                }
            }
            if mode == ExplorerMode::Local
                && has_workspace
                && small_icon_btn(ui, "+W", "Add Folder to Workspace")
            {
                action = Some(FileTreeAction::AddWorkspaceFolderDialog);
            }
            if mode == ExplorerMode::Local
                && small_icon_btn(ui, "Folder", "Open Folder as Workspace (Ctrl+Shift+O)")
            {
                action = Some(FileTreeAction::OpenLocalFolderDialog);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new("EXPLORER")
                            .size(11.0)
                            .color(theme::text_secondary()),
                    )
                    .truncate(),
                );
            });
        },
    );

    // Mode switcher when remote is connected (fixed to available width so long host labels never widen sidebar)
    if remote_connected {
        ui.add_space(2.0);
        let switch_w = ui.available_width().max(60.0);
        ui.allocate_ui_with_layout(
            Vec2::new(switch_w, 22.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let local_w = 50.0f32.min((switch_w * 0.35).max(40.0));
                let local_btn = egui::Button::new(
                    RichText::new("Local")
                        .size(11.5)
                        .color(if mode == ExplorerMode::Local {
                            theme::text_bright()
                        } else {
                            theme::text_secondary()
                        }),
                )
                .fill(if mode == ExplorerMode::Local {
                    theme::bg_list_active()
                } else {
                    theme::bg_elevated()
                });
                if ui
                    .add_sized(Vec2::new(local_w, 20.0), local_btn)
                    .clicked()
                    && mode != ExplorerMode::Local
                {
                    action = Some(FileTreeAction::SwitchMode(ExplorerMode::Local));
                }

                let remote_title = remote_label.unwrap_or("Remote");
                let remote_w = (switch_w - local_w - 4.0).max(40.0);
                let remote_btn = egui::Button::new(
                    RichText::new(remote_title)
                        .size(11.5)
                        .color(if mode == ExplorerMode::Remote {
                            theme::text_bright()
                        } else {
                            theme::text_secondary()
                        }),
                )
                .truncate()
                .fill(if mode == ExplorerMode::Remote {
                    theme::accent_remote()
                } else {
                    theme::bg_elevated()
                });
                if ui
                    .add_sized(Vec2::new(remote_w, 20.0), remote_btn)
                    .on_hover_text(remote_title)
                    .clicked()
                    && mode != ExplorerMode::Remote
                {
                    action = Some(FileTreeAction::SwitchMode(ExplorerMode::Remote));
                }
            },
        );
    }

    ui.add_space(2.0);
    let divider = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [
            Pos2::new(divider.min.x, divider.min.y),
            Pos2::new(divider.max.x, divider.min.y),
        ],
        Stroke::new(1.0, theme::border_subtle()),
    );
    ui.add_space(4.0);

    // Empty Explorer state (VS Code "No Folder Opened" experience)
    if state.root_dir.is_empty() {
        ui.add_space(8.0);
        ui.label(
            RichText::new(if mode == ExplorerMode::Local {
                "You have not yet opened a folder."
            } else {
                "No remote directory loaded."
            })
            .size(12.5)
            .color(theme::text_primary()),
        );
        ui.add_space(10.0);

        let btn_w = (ui.available_width() - 4.0).clamp(40.0, ui.available_width().max(40.0));
        if ui
            .add_sized(
                Vec2::new(btn_w, 28.0),
                egui::Button::new(RichText::new("Open Folder").color(theme::text_on_accent()))
                    .fill(theme::accent_blue()),
            )
            .clicked()
        {
            action = Some(FileTreeAction::OpenLocalFolderDialog);
        }
        ui.add_space(4.0);
        if ui
            .add_sized(
                Vec2::new(btn_w, 26.0),
                egui::Button::new(RichText::new("Open File...").color(theme::text_primary())),
            )
            .clicked()
        {
            action = Some(FileTreeAction::OpenLocalFileDialog);
        }
        ui.add_space(4.0);
        if ui
            .add_sized(
                Vec2::new(btn_w, 26.0),
                egui::Button::new(RichText::new("New Text File").color(theme::text_primary())),
            )
            .clicked()
        {
            action = Some(FileTreeAction::NewUntitledFile);
        }

        if !remote_connected {
            ui.add_space(14.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(
                RichText::new("Or edit directly on a remote Linux host with zero local cache:")
                    .size(11.5)
                    .color(theme::text_secondary()),
            );
            ui.add_space(8.0);
            if ui
                .add_sized(
                    Vec2::new(btn_w, 28.0),
                    egui::Button::new(
                        RichText::new("Connect Remote Host").color(theme::text_on_accent()),
                    )
                    .fill(theme::accent_remote()),
                )
                .clicked()
            {
                action = Some(FileTreeAction::OpenConnectModal);
            }
        } else if has_local_root && mode == ExplorerMode::Remote {
            ui.add_space(8.0);
            if ui.button("Switch to Local Folder").clicked() {
                action = Some(FileTreeAction::SwitchMode(ExplorerMode::Local));
            }
        }

        return action;
    }

    // Active workspace root bar (truncated title + fixed-width path input so sidebar never self-expands)
    let folder_title = Path::new(&state.root_dir)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| state.root_dir.clone());
    let title_row_w = ui.available_width().max(60.0);
    ui.allocate_ui_with_layout(
        Vec2::new(title_row_w, 18.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            let tag = if mode == ExplorerMode::Remote {
                "REMOTE"
            } else {
                "LOCAL"
            };
            let color = if mode == ExplorerMode::Remote {
                theme::accent_cyan()
            } else {
                theme::text_muted()
            };
            ui.label(RichText::new(tag).size(10.0).color(color));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(folder_title.to_uppercase())
                            .strong()
                            .size(11.5)
                            .color(theme::text_primary()),
                    )
                    .truncate(),
                );
            });
        },
    );

    let path_row_w = ui.available_width().max(60.0);
    if workspace_folders.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            for folder in workspace_folders {
                let is_active = folder == &state.root_dir;
                let name = Path::new(folder)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(folder.as_str());
                let chip_bg = if is_active {
                    theme::bg_list_active()
                } else {
                    theme::bg_elevated()
                };
                egui::Frame::new()
                    .fill(chip_bg)
                    .stroke(Stroke::new(1.0, theme::border_subtle()))
                    .corner_radius(3.0)
                    .inner_margin(egui::Margin::symmetric(5, 1))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(name).size(10.5).color(if is_active {
                                        theme::text_bright()
                                    } else {
                                        theme::text_secondary()
                                    }),
                                )
                                .frame(false),
                            )
                            .on_hover_text(folder)
                            .clicked()
                            && !is_active
                        {
                            action = Some(FileTreeAction::SelectWorkspaceFolder(folder.clone()));
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×").size(10.0).color(theme::text_muted()),
                                )
                                .frame(false),
                            )
                            .on_hover_text(format!("Remove `{name}` from workspace"))
                            .clicked()
                        {
                            action = Some(FileTreeAction::RemoveWorkspaceFolder(folder.clone()));
                        }
                    });
            }
        });
        ui.add_space(3.0);
    }
    ui.allocate_ui_with_layout(
        Vec2::new(path_row_w, 22.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let go_clicked = ui.small_button("Go").clicked();
            let input_w = ui.available_width().max(40.0);
            let edit = ui.add_sized(
                Vec2::new(input_w, 20.0),
                egui::TextEdit::singleline(&mut state.root_input)
                    .clip_text(true)
                    .font(egui::TextStyle::Monospace),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (go_clicked || enter) && !state.root_input.trim().is_empty() {
                action = Some(FileTreeAction::ChangeRoot(
                    state.root_input.trim().to_string(),
                ));
            }
        },
    );

    ui.add_space(4.0);

    let root = state.root_dir.clone();
    egui::ScrollArea::vertical()
        .id_salt(("yare_explorer_scroll", mode as u8))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            render_dir_children(ui, state, &root, 0, mode, &mut action);
        });

    // Modal dialog for New File / New Dir / Rename / Delete
    if let Some(dialog_action) = show_fs_dialog(ui.ctx(), state, mode) {
        action = Some(dialog_action);
    }

    action
}

fn small_icon_btn(ui: &mut egui::Ui, label: &str, tooltip: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(label).size(11.0).color(theme::text_secondary()))
            .frame(false),
    )
    .on_hover_text(tooltip)
    .clicked()
}

const TREE_BASE_X: f32 = 8.0;
const TREE_INDENT_STEP: f32 = 16.0;
const TREE_ICON_SLOT_W: f32 = 22.0;
const TREE_ICON_GAP: f32 = 4.0;

#[inline]
fn tree_row_geometry(row_left: f32, depth: usize) -> (f32, f32) {
    let slot_left = row_left + TREE_BASE_X + (depth as f32) * TREE_INDENT_STEP;
    let icon_cx = slot_left + TREE_ICON_SLOT_W * 0.5;
    let label_x = slot_left + TREE_ICON_SLOT_W + TREE_ICON_GAP;
    (icon_cx, label_x)
}

fn render_dir_children(
    ui: &mut egui::Ui,
    state: &mut FileTreeState,
    dir_path: &str,
    depth: usize,
    mode: ExplorerMode,
    action: &mut Option<FileTreeAction>,
) {
    if state.loading.contains(dir_path) {
        ui.horizontal(|ui| {
            ui.add_space(TREE_BASE_X + (depth as f32) * TREE_INDENT_STEP + TREE_ICON_SLOT_W);
            ui.label(
                RichText::new("Loading...")
                    .size(11.5)
                    .color(theme::text_muted()),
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
            RichText::new("(empty folder)")
                .size(12.0)
                .color(theme::text_muted()),
        );
        return;
    }

    for entry in entries {
        let is_dir = entry.kind == EntryKind::Directory;
        let is_expanded = state.expanded.contains(&entry.path);
        let is_selected = state.selected_path.as_deref() == Some(entry.path.as_str());
        let is_loading_file = !is_dir && state.loading_files.contains(&entry.path);

        let row_h = 22.0;
        let full_w = ui.available_width().max(40.0);
        let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(full_w, row_h), Sense::click());

        let painter = ui.painter_at(row_rect);
        if is_selected {
            painter.rect_filled(row_rect, 2.0, theme::bg_list_active());
        } else if resp.hovered() {
            painter.rect_filled(row_rect, 2.0, theme::bg_hover());
        }

        // VS Code vertical indent guides: strictly for ancestor levels `0..depth`, aligned directly
        // beneath each expanded parent folder's chevron center (never drawn for root siblings).
        for lvl in 0..depth {
            let (ancestor_cx, _) = tree_row_geometry(row_rect.min.x, lvl);
            let gx = ancestor_cx.round() + 0.5;
            painter.line_segment(
                [Pos2::new(gx, row_rect.min.y), Pos2::new(gx, row_rect.max.y)],
                Stroke::new(1.0, theme::border_subtle()),
            );
        }

        // Identical icon slot + label_x for sibling folders AND files so sibling files NEVER
        // look visually indented under the last folder above them!
        let (icon_cx, label_x) = tree_row_geometry(row_rect.min.x, depth);
        let cy = row_rect.center().y;

        if is_dir {
            let chevron_color = if is_selected || resp.hovered() {
                theme::text_bright()
            } else {
                theme::text_primary()
            };
            theme::paint_chevron(&painter, Pos2::new(icon_cx, cy), is_expanded, 7.5, chevron_color);
            painter.text(
                Pos2::new(label_x, cy),
                Align2::LEFT_CENTER,
                &entry.name,
                egui::FontId::proportional(12.5),
                if is_selected {
                    theme::text_bright()
                } else {
                    theme::text_primary()
                },
            );
        } else {
            let icon_color = if is_selected {
                theme::text_bright()
            } else if entry.kind == EntryKind::Symlink {
                theme::accent_cyan()
            } else {
                theme::text_secondary()
            };
            theme::paint_file_outline_icon(&painter, Pos2::new(icon_cx, cy), icon_color);
            let name_color = if is_selected {
                theme::text_bright()
            } else if entry.kind == EntryKind::Symlink {
                theme::accent_cyan()
            } else {
                theme::text_primary()
            };
            painter.text(
                Pos2::new(label_x, cy),
                Align2::LEFT_CENTER,
                &entry.name,
                egui::FontId::proportional(12.5),
                name_color,
            );
            if is_loading_file {
                painter.text(
                    Pos2::new(row_rect.max.x - 6.0, cy),
                    Align2::RIGHT_CENTER,
                    "loading...",
                    egui::FontId::proportional(10.5),
                    theme::accent_amber(),
                );
            }
        }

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
                if ui.button("New File...").clicked() {
                    state.pending_dialog = Some(FsDialogState::NewFile {
                        parent_dir: entry.path.clone(),
                        name: String::new(),
                    });
                    ui.close();
                }
                if ui.button("New Folder...").clicked() {
                    state.pending_dialog = Some(FsDialogState::NewDir {
                        parent_dir: entry.path.clone(),
                        name: String::new(),
                    });
                    ui.close();
                }
                if mode == ExplorerMode::Remote && ui.button("Open Terminal Here").clicked() {
                    *action = Some(FileTreeAction::OpenTerminalInDir(entry.path.clone()));
                    ui.close();
                }
                ui.separator();
            } else if ui.button("Open").clicked() {
                *action = Some(FileTreeAction::OpenFile(entry.clone()));
                ui.close();
            }
            if ui.button("Copy Path").clicked() {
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
                .button(RichText::new("Delete...").color(theme::accent_red()))
                .clicked()
            {
                state.pending_dialog = Some(FsDialogState::ConfirmDelete {
                    entry: entry.clone(),
                });
                ui.close();
            }
        });

        if is_dir && is_expanded {
            render_dir_children(ui, state, &entry.path, depth + 1, mode, action);
        }
    }
}

fn join_path_for_mode(mode: ExplorerMode, parent: &str, child: &str) -> String {
    match mode {
        ExplorerMode::Local => join_local_path(parent, child),
        ExplorerMode::Remote => join_remote_path(parent, child),
    }
}

fn parent_path_for_mode(mode: ExplorerMode, path: &str) -> String {
    match mode {
        ExplorerMode::Local => parent_local_path(path),
        ExplorerMode::Remote => parent_remote_path(path),
    }
}

fn show_fs_dialog(
    ctx: &egui::Context,
    state: &mut FileTreeState,
    mode: ExplorerMode,
) -> Option<FileTreeAction> {
    let mut dialog = state.pending_dialog.take()?;
    let mut action = None;
    let mut close = false;
    let scope_word = if mode == ExplorerMode::Remote {
        "Remote"
    } else {
        "Local"
    };

    match &mut dialog {
        FsDialogState::NewFile { parent_dir, name } => {
            Window::new(format!("New {scope_word} File"))
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("Directory: {parent_dir}"))
                            .size(11.5)
                            .color(theme::text_secondary()),
                    );
                    let edit = ui.text_edit_singleline(name);
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        if (ui.button("Create").clicked() || enter) && !name.trim().is_empty() {
                            let full = join_path_for_mode(mode, parent_dir, name.trim());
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
            Window::new(format!("New {scope_word} Folder"))
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("Parent: {parent_dir}"))
                            .size(11.5)
                            .color(theme::text_secondary()),
                    );
                    let edit = ui.text_edit_singleline(name);
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        if (ui.button("Create").clicked() || enter) && !name.trim().is_empty() {
                            let full = join_path_for_mode(mode, parent_dir, name.trim());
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
            Window::new(format!("Rename {scope_word} Entry"))
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("Current: {old_path}"))
                            .size(11.5)
                            .color(theme::text_secondary()),
                    );
                    let edit = ui.text_edit_singleline(new_name);
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        if (ui.button("Rename").clicked() || enter) && !new_name.trim().is_empty() {
                            let parent = parent_path_for_mode(mode, old_path);
                            let new_path = join_path_for_mode(mode, &parent, new_name.trim());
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
            Window::new(format!("Delete {scope_word} Entry"))
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(format!("Delete `{}`?", entry.path));
                    ui.horizontal(|ui| {
                        if ui
                            .button(RichText::new("Delete").color(theme::accent_red()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rect;

    #[test]
    fn file_tree_scrolls_on_mouse_wheel() {
        let ctx = egui::Context::default();
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 240.0));
        let mut tree = FileTreeState {
            root_dir: "/workspace".to_string(),
            root_input: "/workspace".to_string(),
            ..Default::default()
        };
        let entries: Vec<RemoteEntry> = (0..60)
            .map(|i| RemoteEntry {
                name: format!("file_{i:02}.rs"),
                path: format!("/workspace/file_{i:02}.rs"),
                kind: EntryKind::File,
                size: 128,
                modified_epoch_secs: None,
                permissions: None,
            })
            .collect();
        tree.children.insert("/workspace".to_string(), entries);

        let run_frame = |tree: &mut FileTreeState, raw_input: egui::RawInput| -> f32 {
            let mut content_top = 0.0f32;
            let mut out = ctx.run_ui(raw_input, |ui| {
                egui::Panel::left("test_explorer_panel")
                    .exact_size(240.0)
                    .show(ui, |ui| {
                        show_file_tree(ui, tree, ExplorerMode::Local, false, None, true, &[]);
                    });
                egui::CentralPanel::default().show(ui, |_| {});
            });
            // Measure Y coordinate of the painted "file_00.rs" text shape to verify real scrolling
            for clipped in &out.shapes {
                if let egui::epaint::Shape::Text(ts) = &clipped.shape
                    && ts.galley.text() == "file_00.rs"
                {
                    content_top = ts.pos.y;
                }
            }
            out.textures_delta.clear();
            content_top
        };

        // Frame 1: initial layout with pointer hovering over file tree
        let initial_y = run_frame(
            &mut tree,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                time: Some(0.0),
                events: vec![egui::Event::PointerMoved(Pos2::new(100.0, 160.0))],
                ..Default::default()
            },
        );
        assert!(initial_y > 0.0, "expected file_00.rs to be rendered initially");

        // Frame 2..5: scroll wheel down over file tree and advance time for smooth scroll
        let mut min_y = initial_y;
        for step in 1..=5 {
            let events = if step == 1 {
                vec![
                    egui::Event::PointerMoved(Pos2::new(100.0, 160.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, -3.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            } else {
                vec![egui::Event::PointerMoved(Pos2::new(100.0, 160.0))]
            };
            let y = run_frame(
                &mut tree,
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    time: Some(0.05 * step as f64),
                    events,
                    ..Default::default()
                },
            );
            if y < min_y {
                min_y = y;
            }
        }

        assert!(
            min_y < initial_y - 20.0,
            "file tree should scroll down on mouse wheel (initial_y={initial_y}, min_y={min_y})"
        );
    }

    #[test]
    fn file_tree_panel_keeps_user_resized_width_without_rebounding() {
        let ctx = egui::Context::default();
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let mut tree = FileTreeState {
            root_dir: "/home/dev/very-long-remote-workspace-directory-name".to_string(),
            root_input: "/home/dev/very-long-remote-workspace-directory-name".to_string(),
            ..Default::default()
        };
        tree.children.insert(
            tree.root_dir.clone(),
            vec![
                RemoteEntry {
                    name: "extremely_long_filename_that_should_clip_cleanly_without_expanding_panel.rs"
                        .to_string(),
                    path: "/home/dev/very-long-remote-workspace-directory-name/a.rs".to_string(),
                    kind: EntryKind::File,
                    size: 128,
                    modified_epoch_secs: None,
                    permissions: None,
                },
            ],
        );

        let run_frame = |tree: &mut FileTreeState, raw_input: egui::RawInput| -> f32 {
            let mut panel_w = 0.0f32;
            let mut out = ctx.run_ui(raw_input, |ui| {
                let resp = egui::Panel::left("yare_file_explorer_resize_test")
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
                        show_file_tree(
                            ui,
                            tree,
                            ExplorerMode::Remote,
                            true,
                            Some("⚡ P2P: my-very-long-cloud-pc-name"),
                            true,
                            &[],
                        );
                    });
                panel_w = resp.response.rect.width();
                egui::CentralPanel::default().show(ui, |_| {});
            });
            out.textures_delta.clear();
            panel_w
        };

        // Initial 20 idle frames must stay strictly at default 256px (never creep toward 520px!)
        let mut last_w = 0.0;
        for i in 0..20 {
            last_w = run_frame(
                &mut tree,
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    time: Some(i as f64 * 0.016),
                    ..Default::default()
                },
            );
        }
        assert!(
            (last_w - 256.0).abs() <= 2.0,
            "default panel width drifted instead of staying at 256px: got {last_w}"
        );

        // Simulate user dragging the right edge from x=256 to x=340 and releasing
        let _ = run_frame(
            &mut tree,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                time: Some(0.5),
                events: vec![
                    egui::Event::PointerMoved(Pos2::new(256.0, 200.0)),
                    egui::Event::PointerButton {
                        pos: Pos2::new(256.0, 200.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        let _ = run_frame(
            &mut tree,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                time: Some(0.52),
                events: vec![egui::Event::PointerMoved(Pos2::new(340.0, 200.0))],
                ..Default::default()
            },
        );
        let _ = run_frame(
            &mut tree,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                time: Some(0.54),
                events: vec![egui::Event::PointerButton {
                    pos: Pos2::new(340.0, 200.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );

        // Run 30 post-drag frames: width MUST remain locked at ~340px and NEVER rebound to 520px!
        for i in 0..30 {
            last_w = run_frame(
                &mut tree,
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    time: Some(0.6 + i as f64 * 0.016),
                    ..Default::default()
                },
            );
        }
        assert!(
            (last_w - 340.0).abs() <= 4.0,
            "panel width rebounded after widening! expected ~340px, got {last_w}"
        );

        // Now drag the right edge NARROWER from x=340 down to x=190 and release
        let _ = run_frame(
            &mut tree,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                time: Some(1.2),
                events: vec![
                    egui::Event::PointerMoved(Pos2::new(340.0, 200.0)),
                    egui::Event::PointerButton {
                        pos: Pos2::new(340.0, 200.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        let _ = run_frame(
            &mut tree,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                time: Some(1.22),
                events: vec![egui::Event::PointerMoved(Pos2::new(190.0, 200.0))],
                ..Default::default()
            },
        );
        let _ = run_frame(
            &mut tree,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                time: Some(1.24),
                events: vec![egui::Event::PointerButton {
                    pos: Pos2::new(190.0, 200.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
        );

        for i in 0..30 {
            last_w = run_frame(
                &mut tree,
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    time: Some(1.3 + i as f64 * 0.016),
                    ..Default::default()
                },
            );
        }
        assert!(
            (last_w - 190.0).abs() <= 4.0,
            "panel width rebounded after narrowing! expected ~190px, got {last_w}"
        );
    }

    #[test]
    fn tree_sibling_folders_and_files_share_exact_label_column_while_children_indent() {
        let (root_icon_cx, root_label_x) = tree_row_geometry(10.0, 0);
        let (child_icon_cx, child_label_x) = tree_row_geometry(10.0, 1);
        assert_eq!(root_icon_cx, 10.0 + TREE_BASE_X + TREE_ICON_SLOT_W * 0.5);
        assert_eq!(root_label_x, 10.0 + TREE_BASE_X + TREE_ICON_SLOT_W + TREE_ICON_GAP);
        assert_eq!(child_icon_cx - root_icon_cx, TREE_INDENT_STEP);
        assert_eq!(child_label_x - root_label_x, TREE_INDENT_STEP);
    }
}
