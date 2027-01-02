use std::path::Path;

use gpui::{
    AnyElement, App, ClipboardItem, Entity, FocusHandle, FontWeight, IntoElement, MouseButton,
    ParentElement, Styled, div, prelude::*, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::Input;
use yare_remote::EntryKind;
use yare_workbench::actions::FileTreeAction;
use yare_workbench::state::{ExplorerMode, FileTreeState, FsDialogState};

use crate::inputs::{InputRegistry, submit_active_fs_dialog};
use crate::model::{FileTreeContextMenu, ModelCallback, WorkbenchModel};
use crate::theme::GpuiPalette;

pub fn render_file_tree(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    editor_focus: &FocusHandle,
    pal: GpuiPalette,
    cx: &App,
) -> impl IntoElement {
    let st = model.read(cx);
    let mode = st.wb.explorer_mode;
    let remote_connected = st.wb.connection_info.is_some();
    let remote_label = st.wb.connection_info.as_ref().map(|i| i.label.clone());
    let has_local_root = !st.wb.local_workspace.is_empty();
    let ws_folders = match mode {
        ExplorerMode::Local => st.wb.local_workspace.folders.clone(),
        ExplorerMode::Remote => st.wb.remote_workspace.folders.clone(),
    };
    let tree = match mode {
        ExplorerMode::Local => &st.wb.local_tree,
        ExplorerMode::Remote => &st.wb.remote_tree,
    };
    let root_dir = tree.root_dir.clone();
    let has_workspace = !root_dir.is_empty();

    let hdr_btn = |id: &'static str,
                   label: &'static str,
                   on_click: Box<dyn Fn(&mut WorkbenchModel) + 'static>| {
        let m = model.clone();
        div()
            .id(id)
            .px(px(4.0))
            .py(px(1.0))
            .rounded(px(3.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
            .text_size(px(10.5))
            .text_color(pal.text_secondary)
            .child(label)
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                m.update(cx, |st, cx| {
                    on_click(st);
                    cx.notify();
                });
            })
    };

    let root_for_new_f = root_dir.clone();
    let root_for_new_d = root_dir.clone();
    let root_for_ref = root_dir.clone();

    // Header row
    let header = div()
        .w_full()
        .h(px(24.0))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.text_secondary)
                .child("EXPLORER"),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .when(mode == ExplorerMode::Local, |el| {
                    el.child(hdr_btn(
                        "ft_open_folder",
                        "Folder",
                        Box::new(|st| {
                            st.wb
                                .handle_file_tree_action(FileTreeAction::OpenLocalFolderDialog);
                        }),
                    ))
                })
                .when(mode == ExplorerMode::Local && has_workspace, |el| {
                    el.child(hdr_btn(
                        "ft_add_ws",
                        "+W",
                        Box::new(|st| {
                            st.wb
                                .handle_file_tree_action(FileTreeAction::AddWorkspaceFolderDialog);
                        }),
                    ))
                })
                .when(has_workspace, |el| {
                    el.child(hdr_btn(
                        "ft_new_file",
                        "+F",
                        Box::new(move |st| {
                            let t = match st.wb.explorer_mode {
                                ExplorerMode::Local => &mut st.wb.local_tree,
                                ExplorerMode::Remote => &mut st.wb.remote_tree,
                            };
                            t.pending_dialog = Some(FsDialogState::NewFile {
                                parent_dir: root_for_new_f.clone(),
                                name: String::new(),
                            });
                        }),
                    ))
                    .child(hdr_btn(
                        "ft_new_dir",
                        "+D",
                        Box::new(move |st| {
                            let t = match st.wb.explorer_mode {
                                ExplorerMode::Local => &mut st.wb.local_tree,
                                ExplorerMode::Remote => &mut st.wb.remote_tree,
                            };
                            t.pending_dialog = Some(FsDialogState::NewDir {
                                parent_dir: root_for_new_d.clone(),
                                name: String::new(),
                            });
                        }),
                    ))
                    .child(hdr_btn(
                        "ft_refresh",
                        "↻",
                        Box::new(move |st| {
                            st.wb
                                .handle_file_tree_action(FileTreeAction::RefreshDir(
                                    root_for_ref.clone(),
                                ));
                        }),
                    ))
                }),
        );

    // Optional Local / Remote mode switcher
    let mode_switcher = if remote_connected {
        let m_loc = model.clone();
        let m_rem = model.clone();
        let remote_title = remote_label.unwrap_or_else(|| "Remote".to_string());
        Some(
            div()
                .w_full()
                .flex_none()
                .flex()
                .flex_row()
                .gap(px(4.0))
                .child(
                    div()
                        .id("ft_mode_local")
                        .px(px(8.0))
                        .h(px(21.0))
                        .rounded(px(3.0))
                        .bg(if mode == ExplorerMode::Local {
                            pal.bg_list_active
                        } else {
                            pal.bg_elevated
                        })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(if mode == ExplorerMode::Local {
                            pal.text_bright
                        } else {
                            pal.text_secondary
                        })
                        .child("Local")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_loc.update(cx, |st, cx| {
                                st.wb
                                    .handle_file_tree_action(FileTreeAction::SwitchMode(
                                        ExplorerMode::Local,
                                    ));
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .id("ft_mode_remote")
                        .flex_1()
                        .min_w_0()
                        .px(px(8.0))
                        .h(px(21.0))
                        .rounded(px(3.0))
                        .bg(if mode == ExplorerMode::Remote {
                            pal.accent_remote
                        } else {
                            pal.bg_elevated
                        })
                        .cursor_pointer()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(if mode == ExplorerMode::Remote {
                            pal.text_on_accent
                        } else {
                            pal.text_secondary
                        })
                        .child(remote_title)
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_rem.update(cx, |st, cx| {
                                st.wb
                                    .handle_file_tree_action(FileTreeAction::SwitchMode(
                                        ExplorerMode::Remote,
                                    ));
                                cx.notify();
                            });
                        }),
                ),
        )
    } else {
        None
    };

    // Body: Empty state OR active workspace tree
    let body: AnyElement = if !has_workspace {
        let m_of = model.clone();
        let m_ofi = model.clone();
        let m_new = model.clone();
        let m_rem = model.clone();
        let m_sw = model.clone();
        div()
            .flex_1()
            .w_full()
            .pt(px(8.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(pal.text_primary)
                    .child(if mode == ExplorerMode::Local {
                        "You have not yet opened a folder."
                    } else {
                        "No remote directory loaded."
                    }),
            )
            .child(
                div()
                    .id("ft_empty_open_folder")
                    .w_full()
                    .h(px(28.0))
                    .mt(px(4.0))
                    .rounded(px(4.0))
                    .bg(pal.accent_blue)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .text_color(pal.text_on_accent)
                    .child("Open Folder")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_of.update(cx, |st, cx| {
                            st.wb
                                .handle_file_tree_action(FileTreeAction::OpenLocalFolderDialog);
                            cx.notify();
                        });
                    }),
            )
            .child(
                div()
                    .id("ft_empty_open_file")
                    .w_full()
                    .h(px(26.0))
                    .rounded(px(4.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .hover(move |s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .text_color(pal.text_primary)
                    .child("Open File...")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_ofi.update(cx, |st, cx| {
                            st.wb
                                .handle_file_tree_action(FileTreeAction::OpenLocalFileDialog);
                            cx.notify();
                        });
                    }),
            )
            .child(
                div()
                    .id("ft_empty_new_file")
                    .w_full()
                    .h(px(26.0))
                    .rounded(px(4.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .hover(move |s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .text_color(pal.text_primary)
                    .child("New Text File")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_new.update(cx, |st, cx| {
                            st.wb
                                .handle_file_tree_action(FileTreeAction::NewUntitledFile);
                            cx.notify();
                        });
                    }),
            )
            .when(!remote_connected, |el| {
                el.child(
                    div()
                        .w_full()
                        .h(px(1.0))
                        .my(px(8.0))
                        .bg(pal.border_subtle),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(pal.text_secondary)
                        .child("Or edit directly on a remote Linux host with zero local cache:"),
                )
                .child(
                    div()
                        .id("ft_empty_connect")
                        .w_full()
                        .h(px(28.0))
                        .mt(px(4.0))
                        .rounded(px(4.0))
                        .bg(pal.accent_remote)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(pal.text_on_accent)
                        .child("Connect Remote Host")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_rem.update(cx, |st, cx| {
                                st.wb
                                    .handle_file_tree_action(FileTreeAction::OpenConnectModal);
                                cx.notify();
                            });
                        }),
                )
            })
            .when(remote_connected && has_local_root && mode == ExplorerMode::Remote, |el| {
                el.child(
                    div()
                        .id("ft_switch_local")
                        .mt(px(6.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(pal.bg_elevated)
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(pal.text_primary)
                        .child("Switch to Local Folder")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_sw.update(cx, |st, cx| {
                                st.wb
                                    .handle_file_tree_action(FileTreeAction::SwitchMode(
                                        ExplorerMode::Local,
                                    ));
                                cx.notify();
                            });
                        }),
                )
            })
            .into_any_element()
    } else {
        let folder_title = Path::new(&root_dir)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| root_dir.clone())
            .to_uppercase();

        let ws_chips: Option<AnyElement> = if ws_folders.len() > 1 {
            let chips: Vec<AnyElement> = ws_folders
                .iter()
                .enumerate()
                .map(|(i, folder)| {
                    let is_active = folder == &root_dir;
                    let name = Path::new(folder)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(folder.as_str())
                        .to_string();
                    let f_sel = folder.clone();
                    let f_rem = folder.clone();
                    let m_s = model.clone();
                    let m_r = model.clone();
                    div()
                        .px(px(5.0))
                        .py(px(1.5))
                        .rounded(px(3.0))
                        .bg(if is_active {
                            pal.bg_list_active
                        } else {
                            pal.bg_elevated
                        })
                        .border_1()
                        .border_color(pal.border_subtle)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id(("ft_ws_chip", i))
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(if is_active {
                                    pal.text_bright
                                } else {
                                    pal.text_secondary
                                })
                                .child(name)
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    if !is_active {
                                        m_s.update(cx, |st, cx| {
                                            st.wb.handle_file_tree_action(
                                                FileTreeAction::SelectWorkspaceFolder(
                                                    f_sel.clone(),
                                                ),
                                            );
                                            cx.notify();
                                        });
                                    }
                                }),
                        )
                        .child(
                            div()
                                .id(("ft_ws_rm", i))
                                .cursor_pointer()
                                .text_size(px(10.0))
                                .text_color(pal.text_muted)
                                .hover(move |s| s.text_color(pal.accent_red))
                                .child("×")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    m_r.update(cx, |st, cx| {
                                        st.wb.handle_file_tree_action(
                                            FileTreeAction::RemoveWorkspaceFolder(f_rem.clone()),
                                        );
                                        cx.notify();
                                    });
                                }),
                        )
                        .into_any_element()
                })
                .collect();
            Some(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.0))
                    .children(chips)
                    .into_any_element(),
            )
        } else {
            None
        };

        let mut rows = Vec::new();
        let mut row_counter = 0usize;
        collect_tree_rows(
            model,
            editor_focus,
            tree,
            &root_dir,
            0,
            pal,
            &mut row_counter,
            &mut rows,
        );

        let m_go = model.clone();

        div()
            .flex_1()
            .w_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(4.0))
            // Active root header
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(pal.text_primary)
                            .child(folder_title),
                    )
                    .child(
                        div()
                            .text_size(px(9.5))
                            .text_color(if mode == ExplorerMode::Remote {
                                pal.accent_cyan
                            } else {
                                pal.text_muted
                            })
                            .child(if mode == ExplorerMode::Remote {
                                "REMOTE"
                            } else {
                                "LOCAL"
                            }),
                    ),
            )
            .children(ws_chips)
            // Path bar + Go button
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&inputs.explorer_root).xsmall()),
                    )
                    .child(
                        div()
                            .id("ft_go_root")
                            .px(px(7.0))
                            .h(px(22.0))
                            .rounded(px(3.0))
                            .bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border_strong)
                            .hover(move |s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .text_size(px(10.5))
                            .text_color(pal.text_primary)
                            .child("Go")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_go.update(cx, |st, cx| {
                                    let target = match st.wb.explorer_mode {
                                        ExplorerMode::Local => {
                                            st.wb.local_tree.root_input.trim().to_string()
                                        }
                                        ExplorerMode::Remote => {
                                            st.wb.remote_tree.root_input.trim().to_string()
                                        }
                                    };
                                    if !target.is_empty() {
                                        st.wb.handle_file_tree_action(FileTreeAction::ChangeRoot(
                                            target,
                                        ));
                                    }
                                    cx.notify();
                                });
                            }),
                    ),
            )
            // Scrollable entries list
            .child(
                div()
                    .id("yare_file_tree_scroll")
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .children(rows),
            )
            .into_any_element()
    };

    div()
        .w_full()
        .h_full()
        .px(px(8.0))
        .py(px(6.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(header)
        .children(mode_switcher)
        .child(div().w_full().h(px(1.0)).bg(pal.border_subtle))
        .child(body)
}

#[allow(clippy::too_many_arguments)]
fn collect_tree_rows(
    model: &Entity<WorkbenchModel>,
    editor_focus: &FocusHandle,
    tree: &FileTreeState,
    dir_path: &str,
    depth: usize,
    pal: GpuiPalette,
    row_counter: &mut usize,
    out: &mut Vec<AnyElement>,
) {
    if tree.loading.contains(dir_path) {
        out.push(
            div()
                .pl(px(8.0 + (depth as f32) * 14.0 + 18.0))
                .py(px(2.0))
                .text_size(px(11.0))
                .text_color(pal.text_muted)
                .child("Loading...")
                .into_any_element(),
        );
        return;
    }

    let Some(entries) = tree.children.get(dir_path) else {
        return;
    };
    if entries.is_empty() && depth == 0 {
        out.push(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .text_size(px(11.5))
                .text_color(pal.text_muted)
                .child("(empty folder)")
                .into_any_element(),
        );
        return;
    }

    for entry in entries {
        let row_id = *row_counter;
        *row_counter += 1;

        let is_dir = entry.kind == EntryKind::Directory;
        let is_expanded = tree.expanded.contains(&entry.path);
        let is_selected = tree.selected_path.as_deref() == Some(entry.path.as_str());
        let is_loading_file = !is_dir && tree.loading_files.contains(&entry.path);

        let indent_guides: Vec<AnyElement> = (0..depth)
            .map(|_| {
                div()
                    .w(px(14.0))
                    .h_full()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(div().w(px(1.0)).h_full().bg(pal.border_subtle))
                    .into_any_element()
            })
            .collect();

        let glyph = if is_dir {
            if is_expanded { "▾" } else { "▸" }
        } else {
            "▤"
        };
        let glyph_color = if is_selected {
            pal.text_bright
        } else if is_dir {
            pal.text_primary
        } else if entry.kind == EntryKind::Symlink {
            pal.accent_cyan
        } else {
            pal.text_secondary
        };
        let name_color = if is_selected {
            pal.text_bright
        } else if entry.kind == EntryKind::Symlink {
            pal.accent_cyan
        } else {
            pal.text_primary
        };

        let entry_click = entry.clone();
        let entry_ctx = entry.clone();
        let m_left = model.clone();
        let m_right = model.clone();
        let focus = editor_focus.clone();

        out.push(
            div()
                .id(("ft_row", row_id))
                .w_full()
                .h(px(22.0))
                .px(px(6.0))
                .rounded(px(3.0))
                .bg(if is_selected {
                    pal.bg_list_active
                } else {
                    gpui::Hsla::transparent_black()
                })
                .hover(move |s| {
                    if is_selected {
                        s
                    } else {
                        s.bg(pal.bg_hover)
                    }
                })
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .children(indent_guides)
                .child(
                    div()
                        .w(px(16.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.5))
                        .text_color(glyph_color)
                        .child(glyph),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(12.0))
                        .text_color(name_color)
                        .child(entry.name.clone()),
                )
                .when(is_loading_file, |el| {
                    el.child(
                        div()
                            .text_size(px(10.0))
                            .text_color(pal.accent_amber)
                            .child("loading..."),
                    )
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    m_left.update(cx, |st, cx| {
                        st.close_transient_menus();
                        let mode = st.wb.explorer_mode;
                        let t = match mode {
                            ExplorerMode::Local => &mut st.wb.local_tree,
                            ExplorerMode::Remote => &mut st.wb.remote_tree,
                        };
                        t.selected_path = Some(entry_click.path.clone());
                        if is_dir {
                            if t.expanded.contains(&entry_click.path) {
                                t.expanded.remove(&entry_click.path);
                            } else {
                                t.expanded.insert(entry_click.path.clone());
                                if !t.children.contains_key(&entry_click.path) {
                                    st.wb.handle_file_tree_action(FileTreeAction::ExpandDir(
                                        entry_click.path.clone(),
                                    ));
                                }
                            }
                        } else {
                            st.wb.extension_detail = None;
                            st.wb
                                .handle_file_tree_action(FileTreeAction::OpenFile(
                                    entry_click.clone(),
                                ));
                        }
                        cx.notify();
                    });
                    if !is_dir {
                        window.focus(&focus, cx);
                    }
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    m_right.update(cx, |st, cx| {
                        st.close_transient_menus();
                        let t = match st.wb.explorer_mode {
                            ExplorerMode::Local => &mut st.wb.local_tree,
                            ExplorerMode::Remote => &mut st.wb.remote_tree,
                        };
                        t.selected_path = Some(entry_ctx.path.clone());
                        st.file_tree_context = Some(FileTreeContextMenu {
                            entry: entry_ctx.clone(),
                            position: ev.position,
                        });
                        cx.notify();
                    });
                })
                .into_any_element(),
        );

        if is_dir && is_expanded {
            collect_tree_rows(
                model,
                editor_focus,
                tree,
                &entry.path,
                depth + 1,
                pal,
                row_counter,
                out,
            );
        }
    }
}

pub fn render_file_tree_context_menu(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let menu = st.file_tree_context.clone()?;
    let mode = st.wb.explorer_mode;
    let is_dir = menu.entry.kind == EntryKind::Directory;

    let item = |id: &'static str,
                label: &'static str,
                danger: bool,
                on_click: ModelCallback|
     -> AnyElement {
        let m = model.clone();
        div()
            .id(id)
            .w_full()
            .h(px(24.0))
            .px(px(10.0))
            .rounded(px(3.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.bg_list_active))
            .flex()
            .items_center()
            .text_size(px(12.0))
            .text_color(if danger {
                pal.accent_red
            } else {
                pal.text_primary
            })
            .child(label)
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                m.update(cx, |st, cx| {
                    st.file_tree_context = None;
                    on_click(st, cx);
                    cx.notify();
                });
            })
            .into_any_element()
    };

    let mut items = Vec::new();
    if is_dir {
        let p_ref = menu.entry.path.clone();
        items.push(item(
            "ft_ctx_refresh",
            "Refresh",
            false,
            Box::new(move |st, _| {
                st.wb
                    .handle_file_tree_action(FileTreeAction::RefreshDir(p_ref.clone()));
            }),
        ));
        let p_nf = menu.entry.path.clone();
        items.push(item(
            "ft_ctx_new_file",
            "New File...",
            false,
            Box::new(move |st, _| {
                let t = match st.wb.explorer_mode {
                    ExplorerMode::Local => &mut st.wb.local_tree,
                    ExplorerMode::Remote => &mut st.wb.remote_tree,
                };
                t.pending_dialog = Some(FsDialogState::NewFile {
                    parent_dir: p_nf.clone(),
                    name: String::new(),
                });
            }),
        ));
        let p_nd = menu.entry.path.clone();
        items.push(item(
            "ft_ctx_new_dir",
            "New Folder...",
            false,
            Box::new(move |st, _| {
                let t = match st.wb.explorer_mode {
                    ExplorerMode::Local => &mut st.wb.local_tree,
                    ExplorerMode::Remote => &mut st.wb.remote_tree,
                };
                t.pending_dialog = Some(FsDialogState::NewDir {
                    parent_dir: p_nd.clone(),
                    name: String::new(),
                });
            }),
        ));
        if mode == ExplorerMode::Remote {
            let p_term = menu.entry.path.clone();
            items.push(item(
                "ft_ctx_term",
                "Open Terminal Here",
                false,
                Box::new(move |st, _| {
                    st.wb
                        .handle_file_tree_action(FileTreeAction::OpenTerminalInDir(p_term.clone()));
                }),
            ));
        }
        items.push(
            div()
                .w_full()
                .h(px(1.0))
                .my(px(3.0))
                .bg(pal.border_subtle)
                .into_any_element(),
        );
    } else {
        let e_open = menu.entry.clone();
        items.push(item(
            "ft_ctx_open",
            "Open",
            false,
            Box::new(move |st, _| {
                st.wb.extension_detail = None;
                st.wb
                    .handle_file_tree_action(FileTreeAction::OpenFile(e_open.clone()));
            }),
        ));
    }

    let p_copy = menu.entry.path.clone();
    items.push(item(
        "ft_ctx_copy",
        "Copy Path",
        false,
        Box::new(move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(p_copy.clone()));
        }),
    ));
    let p_ren = menu.entry.path.clone();
    let n_ren = menu.entry.name.clone();
    items.push(item(
        "ft_ctx_rename",
        "Rename...",
        false,
        Box::new(move |st, _| {
            let t = match st.wb.explorer_mode {
                ExplorerMode::Local => &mut st.wb.local_tree,
                ExplorerMode::Remote => &mut st.wb.remote_tree,
            };
            t.pending_dialog = Some(FsDialogState::Rename {
                old_path: p_ren.clone(),
                new_name: n_ren.clone(),
            });
        }),
    ));
    let e_del = menu.entry.clone();
    items.push(item(
        "ft_ctx_delete",
        "Delete...",
        true,
        Box::new(move |st, _| {
            let t = match st.wb.explorer_mode {
                ExplorerMode::Local => &mut st.wb.local_tree,
                ExplorerMode::Remote => &mut st.wb.remote_tree,
            };
            t.pending_dialog = Some(FsDialogState::ConfirmDelete {
                entry: e_del.clone(),
            });
        }),
    ));

    Some(
        div()
            .id("yare_ft_context_menu")
            .absolute()
            .left(menu.position.x - st.frame_inset.x)
            .top(menu.position.y - st.frame_inset.y)
            .min_w(px(170.0))
            .p(px(4.0))
            .rounded(px(5.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_md()
            .flex()
            .flex_col()
            .children(items)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .into_any_element(),
    )
}

pub fn render_fs_dialog(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let mode = st.wb.explorer_mode;
    let tree = match mode {
        ExplorerMode::Local => &st.wb.local_tree,
        ExplorerMode::Remote => &st.wb.remote_tree,
    };
    let dialog = tree.pending_dialog.as_ref()?;
    let scope = if mode == ExplorerMode::Remote {
        "Remote"
    } else {
        "Local"
    };

    let (title, subtitle, confirm_lbl, is_delete) = match dialog {
        FsDialogState::NewFile { parent_dir, .. } => (
            format!("New {scope} File"),
            format!("Directory: {parent_dir}"),
            "Create",
            false,
        ),
        FsDialogState::NewDir { parent_dir, .. } => (
            format!("New {scope} Folder"),
            format!("Parent: {parent_dir}"),
            "Create",
            false,
        ),
        FsDialogState::Rename { old_path, .. } => (
            format!("Rename {scope} Entry"),
            format!("Current: {old_path}"),
            "Rename",
            false,
        ),
        FsDialogState::ConfirmDelete { entry } => (
            format!("Delete {scope} Entry"),
            format!("Delete `{}`?", entry.path),
            "Delete",
            true,
        ),
    };

    let m_ok = model.clone();
    let m_cancel = model.clone();

    Some(
        div()
            .id("yare_fs_dialog_backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::Hsla::black().opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(420.0))
                    .p(px(16.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text_bright)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(pal.text_secondary)
                            .child(subtitle),
                    )
                    .when(!is_delete, |el| {
                        el.child(Input::new(&inputs.fs_dialog_input).small())
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("fs_dlg_cancel")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(pal.bg_chrome)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .hover(move |s| s.bg(pal.bg_hover))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_primary)
                                    .child("Cancel")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_cancel.update(cx, |st, cx| {
                                            let t = match st.wb.explorer_mode {
                                                ExplorerMode::Local => &mut st.wb.local_tree,
                                                ExplorerMode::Remote => &mut st.wb.remote_tree,
                                            };
                                            t.pending_dialog = None;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .id("fs_dlg_ok")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(if is_delete {
                                        pal.accent_red
                                    } else {
                                        pal.accent_blue
                                    })
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(pal.text_on_accent)
                                    .child(confirm_lbl)
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_ok.update(cx, |st, cx| {
                                            submit_active_fs_dialog(st);
                                            cx.notify();
                                        });
                                    }),
                            ),
                    ),
            )
            .into_any_element(),
    )
}
