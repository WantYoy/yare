use gpui::{
    AnyElement, App, Entity, FontWeight, IntoElement, MouseButton, ParentElement, Styled, div,
    prelude::*, px,
};
use yare_remote::save_config;
use yare_syntax::GrammarBackend;
use yare_workbench::state::{BottomPanelTab, LspServerSlot};

use crate::model::{StatusMenuKind, WorkbenchModel};
use crate::theme::GpuiPalette;

pub fn render_status_bar(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> impl IntoElement {
    let st = model.read(cx);
    let is_remote = st.wb.connection_info.is_some();
    let badge_fill = if is_remote {
        pal.accent_remote
    } else {
        pal.accent_blue
    };
    let badge_text = if let Some(info) = &st.wb.connection_info {
        format!(" ><  {} ", info.label)
    } else if st.wb.connect_modal.connecting {
        " ><  Connecting... ".to_string()
    } else {
        " ><  Local ".to_string()
    };

    let (err_cnt, warn_cnt) = st.wb.diagnostic_counts();
    let prob_text = format!("✕ {err_cnt}  ▲ {warn_cnt}");
    let prob_color = if err_cnt > 0 {
        pal.accent_red
    } else if warn_cnt > 0 {
        pal.accent_amber
    } else {
        pal.text_secondary
    };

    let (status_msg, status_color) = if let Some(toast) = &st.wb.toast {
        (
            toast.text.clone(),
            if toast.is_error {
                pal.accent_red
            } else {
                pal.accent_green
            },
        )
    } else if is_remote {
        (
            "Zero-Local-Cache Remote Mode".to_string(),
            pal.text_secondary,
        )
    } else {
        (
            "Ready — Drop files here or press Ctrl+N / Ctrl+O".to_string(),
            pal.text_secondary,
        )
    };

    let font_size = st.wb.config.editor.font_size;
    let status_themes = st.wb.plugins.all_themes();
    let active_theme_id = st.wb.resolved_active_theme_id();
    let theme_label = if !status_themes.is_empty() {
        let lbl = active_theme_id
            .as_deref()
            .and_then(|id| {
                status_themes
                    .iter()
                    .find(|th| th.id == id)
                    .map(|th| th.label.as_str())
            })
            .unwrap_or("Minimal Default");
        let icon = if pal.is_light { "☀" } else { "◑" };
        Some(format!("{icon} {lbl}"))
    } else {
        None
    };

    let mut right_items: Vec<AnyElement> = Vec::new();

    if let Some(active_idx) = st.wb.active_tab.filter(|&i| i < st.wb.tabs.len()) {
        let tab = &st.wb.tabs[active_idx];
        let pos = tab.editor.cursor_position();
        let indent_str = if st.wb.config.editor.insert_spaces {
            format!("Spaces: {}", st.wb.config.editor.tab_size)
        } else {
            format!("Tab Size: {}", st.wb.config.editor.tab_size)
        };

        right_items.push(
            div()
                .text_size(px(11.0))
                .text_color(pal.text_primary)
                .child(format!("Ln {}, Col {}", pos.line + 1, pos.column + 1))
                .into_any_element(),
        );
        right_items.push(
            div()
                .text_size(px(11.0))
                .text_color(pal.text_secondary)
                .child(indent_str)
                .into_any_element(),
        );
        right_items.push(
            div()
                .text_size(px(11.0))
                .text_color(pal.text_secondary)
                .child("UTF-8")
                .into_any_element(),
        );

        // Live LSP progress & status indicator
        if let Some((lsp_key, _, plugin)) = st.wb.tab_lsp_binding(tab) {
            if let Some(prog) = st
                .wb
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
                    let short: String = msg.chars().take(24).collect();
                    label.push_str(&format!(": {short}"));
                }
                right_items.push(
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.accent_amber)
                        .child(label)
                        .into_any_element(),
                );
            }

            let (lsp_label, lsp_color) = match st.wb.lsp_servers.get(&lsp_key) {
                Some(LspServerSlot::Ready { server_name, .. }) => {
                    (format!("LSP: {server_name}"), pal.accent_green)
                }
                Some(LspServerSlot::Starting { plugin_name, .. }) => {
                    (format!("LSP: starting ({plugin_name})..."), pal.accent_amber)
                }
                Some(LspServerSlot::Failed(_)) => {
                    (format!("LSP: {} error", plugin.plugin_name), pal.accent_red)
                }
                None => (format!("LSP: {}", plugin.plugin_name), pal.text_muted),
            };
            let m_lsp = model.clone();
            let key_clone = lsp_key.clone();
            let plugin_clone = plugin.clone();
            right_items.push(
                div()
                    .id("sb_lsp_restart")
                    .px(px(4.0))
                    .rounded(px(2.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.bg_hover))
                    .text_size(px(11.0))
                    .text_color(lsp_color)
                    .child(lsp_label)
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        m_lsp.update(cx, |st, cx| {
                            if let Some(i) = st.wb.active_tab
                                && let Some(tab) = st.wb.tabs.get(i)
                            {
                                let roots = st.wb.workspace_roots_for_tab(tab, &plugin_clone);
                                st.wb.lsp_progress.retain(|(k, _), _| k != &key_clone);
                                if let Some(LspServerSlot::Ready { client, .. }) =
                                    st.wb.lsp_servers.remove(&key_clone)
                                {
                                    st.wb.rt.spawn(async move {
                                        client.shutdown().await;
                                    });
                                } else {
                                    st.wb.lsp_servers.remove(&key_clone);
                                }
                                st.wb.reset_tabs_for_lsp_key(&key_clone);
                                st.wb.start_lsp_server(
                                    key_clone.clone(),
                                    plugin_clone.clone(),
                                    roots,
                                );
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        }

        // Syntax highlighter selector or Plain Text language label
        if !tab.grammar_candidates.is_empty() {
            let (hl_label, hl_color) = if tab.grammar_conflict_unresolved {
                (
                    format!("⚠ Choose Highlighter ({})", tab.grammar_candidates.len()),
                    pal.accent_amber,
                )
            } else if !tab.active_grammar_label.is_empty() {
                let suffix = if tab.grammar_candidates.len() > 1 {
                    format!(" ({})", tab.grammar_candidates.len())
                } else {
                    String::new()
                };
                let col = match tab.active_grammar_engine {
                    Some(GrammarBackend::SweetLine) => pal.accent_cyan,
                    Some(GrammarBackend::TextMate) => pal.text_primary,
                    None => pal.text_muted,
                };
                (format!("{}{suffix}", tab.active_grammar_label), col)
            } else {
                (
                    format!("Syntax: Off ({})", tab.grammar_candidates.len()),
                    pal.text_muted,
                )
            };
            let m_hl = model.clone();
            right_items.push(
                div()
                    .id("sb_highlighter_btn")
                    .px(px(5.0))
                    .rounded(px(2.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.bg_hover))
                    .text_size(px(11.0))
                    .text_color(hl_color)
                    .child(hl_label)
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        m_hl.update(cx, |st, cx| {
                            st.open_top_menu = None;
                            st.open_status_menu =
                                if st.open_status_menu == Some(StatusMenuKind::Highlighter) {
                                    None
                                } else {
                                    Some(StatusMenuKind::Highlighter)
                                };
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        } else {
            right_items.push(
                div()
                    .text_size(px(11.0))
                    .text_color(pal.text_primary)
                    .child(tab.language_name.clone())
                    .into_any_element(),
            );
        }
    } else {
        right_items.push(
            div()
                .text_size(px(11.0))
                .text_color(pal.text_muted)
                .child("SweetEditor")
                .into_any_element(),
        );
    }

    // Theme switcher
    if let Some(t_lbl) = theme_label {
        let m_th = model.clone();
        right_items.push(
            div()
                .id("sb_theme_btn")
                .px(px(5.0))
                .rounded(px(2.0))
                .cursor_pointer()
                .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                .text_size(px(11.0))
                .text_color(pal.text_secondary)
                .child(t_lbl)
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    m_th.update(cx, |st, cx| {
                        st.open_top_menu = None;
                        st.open_status_menu =
                            if st.open_status_menu == Some(StatusMenuKind::Theme) {
                                None
                            } else {
                                Some(StatusMenuKind::Theme)
                            };
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
    }

    // Font size button -> Settings
    let m_font = model.clone();
    right_items.push(
        div()
            .id("sb_font_size")
            .px(px(5.0))
            .rounded(px(2.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
            .text_size(px(11.0))
            .text_color(pal.text_secondary)
            .child(format!("{font_size:.0}px"))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                m_font.update(cx, |st, cx| {
                    st.wb.settings_open = !st.wb.settings_open;
                    cx.notify();
                });
            })
            .into_any_element(),
    );

    let m_remote = model.clone();
    let m_prob = model.clone();

    div()
        .w_full()
        .h(px(24.0))
        .flex_none()
        .bg(pal.bg_chrome)
        .border_t_1()
        .border_color(pal.border_subtle)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .pr(px(8.0))
        // Left section
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .h_full()
                .min_w_0()
                .child(
                    div()
                        .id("sb_remote_badge")
                        .h_full()
                        .px(px(8.0))
                        .bg(badge_fill)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(pal.text_on_accent)
                        .child(badge_text)
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            m_remote.update(cx, |st, cx| {
                                st.close_transient_menus();
                                st.wb.connect_modal.open = true;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .id("sb_problems_btn")
                        .px(px(4.0))
                        .rounded(px(2.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.bg_hover))
                        .text_size(px(11.0))
                        .text_color(prob_color)
                        .child(prob_text)
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            m_prob.update(cx, |st, cx| {
                                if st.wb.terminal_visible
                                    && st.wb.bottom_panel_tab == BottomPanelTab::Problems
                                {
                                    st.wb.terminal_visible = false;
                                } else {
                                    st.wb.terminal_visible = true;
                                    st.wb.bottom_panel_tab = BottomPanelTab::Problems;
                                }
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .text_size(px(11.0))
                        .text_color(status_color)
                        .child(status_msg),
                ),
        )
        // Right section
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .children(right_items),
        )
}

pub fn render_status_bar_dropdown(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let kind = st.open_status_menu?;

    let mut rows: Vec<AnyElement> = Vec::new();
    match kind {
        StatusMenuKind::Theme => {
            let themes = st.wb.plugins.all_themes();
            let active_id = st.wb.resolved_active_theme_id();
            rows.push(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.text_secondary)
                    .child("Color Theme")
                    .into_any_element(),
            );
            rows.push(
                div()
                    .w_full()
                    .h(px(1.0))
                    .my(px(2.0))
                    .bg(pal.border_subtle)
                    .into_any_element(),
            );
            for (i, th) in themes.into_iter().enumerate() {
                let selected = active_id.as_deref() == Some(th.id.as_str());
                let icon = if th.ui_theme.eq_ignore_ascii_case("vs")
                    || th.ui_theme.eq_ignore_ascii_case("hc-light")
                {
                    "☀"
                } else {
                    "◑"
                };
                let mark = if selected { "✓" } else { " " };
                let tid = th.id.clone();
                let m = model.clone();
                rows.push(
                    div()
                        .id(("sb_theme_opt", i))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(if selected {
                            pal.bg_list_active
                        } else {
                            gpui::Hsla::transparent_black()
                        })
                        .hover(move |s| s.bg(pal.bg_hover))
                        .text_size(px(11.5))
                        .text_color(if selected {
                            pal.text_bright
                        } else {
                            pal.text_primary
                        })
                        .child(format!("{mark} {icon} {}", th.label))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            m.update(cx, |st, cx| {
                                st.open_status_menu = None;
                                st.wb.config.active_theme = Some(tid.clone());
                                let _ = save_config(&st.wb.config);
                                st.wb.sync_syntax_and_theme();
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                );
            }
            rows.push(
                div()
                    .w_full()
                    .h(px(1.0))
                    .my(px(2.0))
                    .bg(pal.border_subtle)
                    .into_any_element(),
            );
            let min_sel = active_id.is_none();
            let m = model.clone();
            rows.push(
                div()
                    .id("sb_theme_opt_default")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(3.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.bg_hover))
                    .text_size(px(11.5))
                    .text_color(pal.text_secondary)
                    .child(format!(
                        "{} Minimal Default",
                        if min_sel { "✓" } else { " " }
                    ))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        m.update(cx, |st, cx| {
                            st.open_status_menu = None;
                            st.wb.config.active_theme = Some(String::new());
                            let _ = save_config(&st.wb.config);
                            st.wb.sync_syntax_and_theme();
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        }
        StatusMenuKind::Highlighter => {
            let active_idx = st.wb.active_tab?;
            let tab = st.wb.tabs.get(active_idx)?;
            let current_gid = tab.active_grammar_id.clone();
            let unresolved = tab.grammar_conflict_unresolved;
            rows.push(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.text_secondary)
                    .child("Select Syntax Highlight Plugin")
                    .into_any_element(),
            );
            rows.push(
                div()
                    .w_full()
                    .h(px(1.0))
                    .my(px(2.0))
                    .bg(pal.border_subtle)
                    .into_any_element(),
            );
            for (i, cand) in tab.grammar_candidates.iter().enumerate() {
                let selected = current_gid.as_deref() == Some(cand.id.as_str());
                let mark = if selected { "✓" } else { " " };
                let gid = cand.id.clone();
                let m = model.clone();
                rows.push(
                    div()
                        .id(("sb_hl_opt", i))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(if selected {
                            pal.bg_list_active
                        } else {
                            gpui::Hsla::transparent_black()
                        })
                        .hover(move |s| s.bg(pal.bg_hover))
                        .text_size(px(11.5))
                        .text_color(if selected {
                            pal.text_bright
                        } else {
                            pal.text_primary
                        })
                        .child(format!("{mark} {}", cand.display_label()))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            m.update(cx, |st, cx| {
                                st.open_status_menu = None;
                                st.wb.select_grammar_for_tab(active_idx, Some(gid.clone()));
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                );
            }
            rows.push(
                div()
                    .w_full()
                    .h(px(1.0))
                    .my(px(2.0))
                    .bg(pal.border_subtle)
                    .into_any_element(),
            );
            let is_off = current_gid.is_none() && !unresolved;
            let m = model.clone();
            rows.push(
                div()
                    .id("sb_hl_opt_off")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(3.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.bg_hover))
                    .text_size(px(11.5))
                    .text_color(pal.text_secondary)
                    .child(format!(
                        "{} Plain Text (Disable)",
                        if is_off { "✓" } else { " " }
                    ))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        m.update(cx, |st, cx| {
                            st.open_status_menu = None;
                            st.wb.select_grammar_for_tab(active_idx, None);
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        }
    }

    let right_offset = match kind {
        StatusMenuKind::Theme => px(48.0),
        StatusMenuKind::Highlighter => px(160.0),
    };

    Some(
        div()
            .id("yare_status_dropdown")
            .absolute()
            .bottom(px(28.0))
            .right(right_offset)
            .min_w(px(210.0))
            .max_h(px(320.0))
            .overflow_y_scroll()
            .p(px(4.0))
            .rounded(px(5.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_md()
            .flex()
            .flex_col()
            .children(rows)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .into_any_element(),
    )
}
