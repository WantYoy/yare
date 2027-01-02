use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, App, Entity, FontWeight, IntoElement, MouseButton, ParentElement, Styled, div,
    prelude::*, px,
};
use gpui_component::TitleBar;
use yare_remote::save_config;
use yare_workbench::state::{DialogKind, TabSource};

use crate::model::{ModelCallback, TopMenuKind, WorkbenchModel};
use crate::theme::GpuiPalette;
use crate::views::workbench_view::WorkbenchView;

pub fn render_title_bar(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> impl IntoElement {
    let st = model.read(cx);
    let open_menu = st.open_top_menu;
    let conn_info = st.wb.connection_info.clone();
    let connecting = st.wb.connect_modal.connecting;
    let active_tab_ref = st.wb.active_tab.and_then(|i| st.wb.tabs.get(i));
    let has_dirty_active = active_tab_ref.is_some_and(|t| t.dirty);
    let sidebar_visible = st.wb.sidebar_visible;
    let terminal_visible = st.wb.terminal_visible;
    let workspace_title = st.wb.local_workspace.primary_root().map(|primary| {
        let base = Path::new(primary)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(primary);
        if st.wb.local_workspace.folders.len() > 1 {
            format!("{base} (+{})", st.wb.local_workspace.folders.len() - 1)
        } else {
            base.to_string()
        }
    });

    let center_label = if let Some(info) = &conn_info {
        format!("{}  ({}@{})", info.label, info.username, info.host)
    } else if connecting {
        "Connecting to remote host...".to_string()
    } else if let Some(folder) = workspace_title {
        format!("{folder}  —  yare")
    } else {
        "yare  —  Local & Remote Code Editor".to_string()
    };

    let m_left = model.clone();
    let m_pill = model.clone();
    let m_save = model.clone();
    let m_run = model.clone();
    let m_side = model.clone();
    let m_term = model.clone();

    let menu_btn = |id: &'static str, label: &'static str, kind: TopMenuKind| {
        let is_open = open_menu == Some(kind);
        let m = m_left.clone();
        div()
            .id(id)
            .px(px(7.0))
            .py(px(3.0))
            .rounded(px(3.0))
            .cursor_pointer()
            .bg(if is_open {
                pal.bg_list_active
            } else {
                gpui::Hsla::transparent_black()
            })
            .hover(move |s| s.bg(pal.bg_hover))
            .text_size(px(12.0))
            .text_color(if is_open {
                pal.text_bright
            } else {
                pal.text_primary
            })
            .child(label)
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                m.update(cx, |st, cx| {
                    st.open_status_menu = None;
                    st.file_tree_context = None;
                    st.terminal_context = None;
                    st.open_top_menu = if st.open_top_menu == Some(kind) {
                        None
                    } else {
                        Some(kind)
                    };
                    cx.notify();
                });
            })
    };

    let m_close_win = model.clone();

    TitleBar::new()
        .bg(pal.bg_chrome)
        .border_b_1()
        .border_color(pal.border_subtle)
        .on_close_window(move |_, window, cx| {
            WorkbenchView::shutdown_model(&m_close_win, cx);
            window.remove_window();
        })
        .child(
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .pr(px(8.0))
                // Left: Monogram + File / Edit / View / Remote menus
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .w(px(20.0))
                                .h(px(19.0))
                                .mr(px(6.0))
                                .rounded(px(3.0))
                                .bg(pal.accent_blue)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(pal.text_on_accent)
                                .child("Y"),
                        )
                        .child(menu_btn("tb_menu_file", "File", TopMenuKind::File))
                        .child(menu_btn("tb_menu_edit", "Edit", TopMenuKind::Edit))
                        .child(menu_btn("tb_menu_view", "View", TopMenuKind::View))
                        .child(menu_btn("tb_menu_remote", "Remote", TopMenuKind::Remote)),
                )
                // Center: Workspace / Remote host pill
                .child(
                    div()
                        .id("tb_center_pill")
                        .max_w(px(400.0))
                        .min_w(px(180.0))
                        .flex_1()
                        .h(px(22.0))
                        .px(px(12.0))
                        .rounded(px(4.0))
                        .bg(pal.bg_elevated)
                        .border_1()
                        .border_color(pal.border_strong)
                        .hover(move |s| s.bg(pal.bg_hover))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .overflow_hidden()
                        .text_size(px(11.5))
                        .text_color(pal.text_secondary)
                        .child(center_label)
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            m_pill.update(cx, |st, cx| {
                                st.close_transient_menus();
                                st.wb.connect_modal.open = true;
                                cx.notify();
                            });
                        }),
                )
                // Right: Save ●, Run, Layout toggles
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .when(has_dirty_active, |el| {
                            el.child(
                                div()
                                    .id("tb_save_btn")
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(pal.bg_hover))
                                    .text_size(px(11.5))
                                    .text_color(pal.accent_amber)
                                    .child("Save ●")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        m_save.update(cx, |st, cx| {
                                            if let Some(idx) = st.wb.active_tab {
                                                st.wb.request_save_tab(idx);
                                            }
                                            cx.notify();
                                        });
                                    }),
                            )
                        })
                        .when(conn_info.is_some(), |el| {
                            el.child(
                                div()
                                    .id("tb_run_btn")
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(pal.bg_hover))
                                    .text_size(px(11.5))
                                    .text_color(pal.accent_green)
                                    .child("▶ Run")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        m_run.update(cx, |st, cx| {
                                            st.close_transient_menus();
                                            st.wb.quick_run.open = true;
                                            st.wb.quick_run.request_focus = true;
                                            cx.notify();
                                        });
                                    }),
                            )
                        })
                        .child(
                            div()
                                .id("tb_toggle_sidebar")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(if sidebar_visible {
                                    pal.bg_elevated
                                } else {
                                    gpui::Hsla::transparent_black()
                                })
                                .hover(move |s| s.bg(pal.bg_hover))
                                .text_size(px(11.0))
                                .text_color(if sidebar_visible {
                                    pal.text_bright
                                } else {
                                    pal.text_muted
                                })
                                .child("◧")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    m_side.update(cx, |st, cx| {
                                        st.wb.sidebar_visible = !st.wb.sidebar_visible;
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .id("tb_toggle_panel")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(if terminal_visible {
                                    pal.bg_elevated
                                } else {
                                    gpui::Hsla::transparent_black()
                                })
                                .hover(move |s| s.bg(pal.bg_hover))
                                .text_size(px(11.0))
                                .text_color(if terminal_visible {
                                    pal.text_bright
                                } else {
                                    pal.text_muted
                                })
                                .child("⬓")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    m_term.update(cx, |st, cx| {
                                        st.wb.terminal_visible = !st.wb.terminal_visible;
                                        cx.notify();
                                    });
                                }),
                        ),
                ),
        )
}

/// Renders the dropdown popover for the currently open File / Edit / View / Remote menu.
pub fn render_top_menu_dropdown(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let kind = st.open_top_menu?;
    let active_tab = st.wb.active_tab.and_then(|i| st.wb.tabs.get(i));
    let has_active_tab = active_tab.is_some();
    let has_local_ws = !st.wb.local_workspace.is_empty();
    let can_open_file_ws =
        active_tab.is_some_and(|t| !matches!(t.source, TabSource::Untitled { .. }));
    let recent_ws = st.wb.config.recent_workspaces.clone();
    let sidebar_visible = st.wb.sidebar_visible;
    let terminal_visible = st.wb.terminal_visible;
    let wrap_lines = st.wb.config.editor.wrap_lines;
    let connected = st.wb.connection_info.is_some();
    let connecting = st.wb.connect_modal.connecting;

    let left_offset = match kind {
        TopMenuKind::File => px(34.0),
        TopMenuKind::Edit => px(72.0),
        TopMenuKind::View => px(112.0),
        TopMenuKind::Remote => px(156.0),
    };

    let mut items: Vec<AnyElement> = Vec::new();
    let sep = || {
        div()
            .w_full()
            .h(px(1.0))
            .my(px(4.0))
            .bg(pal.border_subtle)
            .into_any_element()
    };

    let item = |id: String,
                label: String,
                shortcut: &'static str,
                enabled: bool,
                danger: bool,
                on_click: ModelCallback|
     -> AnyElement {
        let m = model.clone();
        let fg = if !enabled {
            pal.text_muted
        } else if danger {
            pal.accent_red
        } else {
            pal.text_primary
        };
        let mut row = div()
            .id(gpui::ElementId::Name(id.into()))
            .w_full()
            .h(px(24.0))
            .px(px(10.0))
            .rounded(px(3.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .text_size(px(12.0))
            .text_color(fg)
            .child(div().overflow_hidden().child(label));
        if !shortcut.is_empty() {
            row = row.child(
                div()
                    .text_size(px(10.5))
                    .text_color(pal.text_muted)
                    .child(shortcut),
            );
        }
        if enabled {
            row = row
                .cursor_pointer()
                .hover(move |s| s.bg(pal.bg_list_active).text_color(pal.text_bright))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    m.update(cx, |st, cx| {
                        st.open_top_menu = None;
                        on_click(st, cx);
                        cx.notify();
                    });
                });
        }
        row.into_any_element()
    };

    match kind {
        TopMenuKind::File => {
            items.push(item(
                "m_new".into(),
                "New Text File".into(),
                "Ctrl+N",
                true,
                false,
                Box::new(|st, _| st.wb.create_untitled_tab()),
            ));
            items.push(sep());
            items.push(item(
                "m_open_file".into(),
                "Open File...".into(),
                "Ctrl+O",
                true,
                false,
                Box::new(|st, _| st.wb.spawn_file_dialog(DialogKind::OpenFile)),
            ));
            items.push(item(
                "m_open_folder".into(),
                "Open Folder as Workspace...".into(),
                "Ctrl+Shift+O",
                true,
                false,
                Box::new(|st, _| st.wb.spawn_file_dialog(DialogKind::OpenFolder)),
            ));
            items.push(item(
                "m_add_ws".into(),
                "Add Folder to Workspace...".into(),
                "",
                has_local_ws,
                false,
                Box::new(|st, _| st.wb.spawn_file_dialog(DialogKind::AddWorkspaceFolder)),
            ));
            items.push(item(
                "m_open_cur_ws".into(),
                "Open Current File's Project".into(),
                "",
                can_open_file_ws,
                false,
                Box::new(|st, _| st.wb.open_active_file_as_workspace()),
            ));
            if !recent_ws.is_empty() {
                items.push(sep());
                items.push(
                    div()
                        .px(px(10.0))
                        .py(px(2.0))
                        .text_size(px(10.5))
                        .text_color(pal.text_muted)
                        .child("Recent Workspaces")
                        .into_any_element(),
                );
                for (i, ws) in recent_ws.iter().take(5).enumerate() {
                    let short = Path::new(ws)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(ws.as_str())
                        .to_string();
                    let ws_clone = ws.clone();
                    items.push(item(
                        format!("m_recent_{i}"),
                        format!("  {short}"),
                        "",
                        true,
                        false,
                        Box::new(move |st, _| st.wb.open_local_folder(PathBuf::from(&ws_clone))),
                    ));
                }
                items.push(item(
                    "m_clear_recent".into(),
                    "Clear Recent Workspaces".into(),
                    "",
                    true,
                    false,
                    Box::new(|st, _| {
                        st.wb.config.recent_workspaces.clear();
                        let _ = save_config(&st.wb.config);
                    }),
                ));
            }
            items.push(item(
                "m_close_ws".into(),
                "Close Workspace".into(),
                "",
                has_local_ws,
                false,
                Box::new(|st, _| st.wb.close_local_workspace()),
            ));
            items.push(sep());
            items.push(item(
                "m_save".into(),
                "Save".into(),
                "Ctrl+S",
                has_active_tab,
                false,
                Box::new(|st, _| {
                    if let Some(idx) = st.wb.active_tab {
                        st.wb.request_save_tab(idx);
                    }
                }),
            ));
            items.push(item(
                "m_save_as".into(),
                "Save As...".into(),
                "Ctrl+Shift+S",
                has_active_tab,
                false,
                Box::new(|st, _| {
                    if let Some(idx) = st.wb.active_tab {
                        st.wb.spawn_file_dialog(DialogKind::SaveAs { tab_index: idx });
                    }
                }),
            ));
            items.push(sep());
            items.push(item(
                "m_close_tab".into(),
                "Close Editor".into(),
                "Ctrl+W",
                has_active_tab,
                false,
                Box::new(|st, _| {
                    if let Some(idx) = st.wb.active_tab {
                        st.wb.request_close_tab(idx);
                    }
                }),
            ));
        }
        TopMenuKind::Edit => {
            items.push(item(
                "m_find".into(),
                "Find".into(),
                "Ctrl+F",
                has_active_tab,
                false,
                Box::new(|st, _| {
                    st.wb.find_bar.open = !st.wb.find_bar.open;
                    st.wb.find_bar.show_replace = false;
                    st.wb.find_bar.request_focus = st.wb.find_bar.open;
                }),
            ));
            items.push(item(
                "m_replace".into(),
                "Replace".into(),
                "Ctrl+H",
                has_active_tab,
                false,
                Box::new(|st, _| {
                    st.wb.find_bar.open = true;
                    st.wb.find_bar.show_replace = true;
                    st.wb.find_bar.request_focus = true;
                }),
            ));
            items.push(sep());
            items.push(item(
                "m_lsp_comp".into(),
                "Trigger Suggest".into(),
                "Ctrl+Space",
                has_active_tab,
                false,
                Box::new(|st, _| {
                    if let Some(idx) = st.wb.active_tab {
                        let p = st.wb.tabs[idx].editor.cursor_position();
                        st.wb.request_lsp_completion(
                            idx,
                            p.line.max(0) as usize,
                            p.column.max(0) as usize,
                            None,
                            true,
                        );
                    }
                }),
            ));
            items.push(item(
                "m_lsp_hover".into(),
                "Show Hover Info".into(),
                "Ctrl+K",
                has_active_tab,
                false,
                Box::new(|st, _| {
                    if let Some(idx) = st.wb.active_tab {
                        let p = st.wb.tabs[idx].editor.cursor_position();
                        st.wb.request_lsp_hover(
                            idx,
                            p.line.max(0) as usize,
                            p.column.max(0) as usize,
                            false,
                        );
                    }
                }),
            ));
            items.push(item(
                "m_lsp_def".into(),
                "Go to Definition".into(),
                "F12",
                has_active_tab,
                false,
                Box::new(|st, _| {
                    if let Some(idx) = st.wb.active_tab {
                        let p = st.wb.tabs[idx].editor.cursor_position();
                        st.wb.request_lsp_definition(
                            idx,
                            p.line.max(0) as usize,
                            p.column.max(0) as usize,
                        );
                    }
                }),
            ));
            items.push(item(
                "m_lsp_fmt".into(),
                "Format Document".into(),
                "Shift+Alt+F",
                has_active_tab,
                false,
                Box::new(|st, _| {
                    if let Some(idx) = st.wb.active_tab {
                        st.wb.request_lsp_format(idx);
                    }
                }),
            ));
        }
        TopMenuKind::View => {
            items.push(item(
                "m_sidebar".into(),
                if sidebar_visible {
                    "Hide Side Bar"
                } else {
                    "Show Side Bar"
                }
                .into(),
                "Ctrl+B",
                true,
                false,
                Box::new(|st, _| st.wb.sidebar_visible = !st.wb.sidebar_visible),
            ));
            items.push(item(
                "m_panel".into(),
                if terminal_visible {
                    "Hide Bottom Panel"
                } else {
                    "Show Bottom Panel"
                }
                .into(),
                "Ctrl+`",
                true,
                false,
                Box::new(|st, _| st.wb.terminal_visible = !st.wb.terminal_visible),
            ));
            items.push(sep());
            items.push(item(
                "m_wrap".into(),
                if wrap_lines {
                    "Disable Word Wrap"
                } else {
                    "Enable Word Wrap"
                }
                .into(),
                "Alt+Z",
                true,
                false,
                Box::new(|st, _| st.wb.toggle_word_wrap()),
            ));
            items.push(sep());
            items.push(item(
                "m_zoom_in".into(),
                "Zoom In".into(),
                "Ctrl+=",
                true,
                false,
                Box::new(|st, _| st.wb.adjust_font_size(1.0)),
            ));
            items.push(item(
                "m_zoom_out".into(),
                "Zoom Out".into(),
                "Ctrl+-",
                true,
                false,
                Box::new(|st, _| st.wb.adjust_font_size(-1.0)),
            ));
        }
        TopMenuKind::Remote => {
            items.push(item(
                "m_conn".into(),
                if connected {
                    "Switch Remote Host..."
                } else {
                    "Connect SSH / Relay Host..."
                }
                .into(),
                "",
                !connecting,
                false,
                Box::new(|st, _| st.wb.connect_modal.open = true),
            ));
            items.push(item(
                "m_new_shell".into(),
                "New Remote Shell".into(),
                "",
                connected,
                false,
                Box::new(|st, _| {
                    let cwd = if st.wb.remote_tree.root_dir.is_empty() {
                        None
                    } else {
                        Some(st.wb.remote_tree.root_dir.clone())
                    };
                    st.wb.spawn_terminal(cwd, None);
                }),
            ));
            items.push(item(
                "m_quick_run".into(),
                "Quick Run on Remote...".into(),
                "F5",
                connected,
                false,
                Box::new(|st, _| {
                    st.wb.quick_run.open = true;
                    st.wb.quick_run.request_focus = true;
                }),
            ));
            if connected {
                items.push(sep());
                items.push(item(
                    "m_disc".into(),
                    "Disconnect Remote".into(),
                    "",
                    true,
                    true,
                    Box::new(|st, _| st.wb.disconnect()),
                ));
            }
        }
    }

    Some(
        div()
            .id("yare_top_menu_dropdown")
            .absolute()
            .top(px(34.0))
            .left(left_offset)
            .min_w(px(230.0))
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
