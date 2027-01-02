use gpui::{
    AnyElement, App, ClipboardItem, Entity, FontWeight, IntoElement, MouseButton, ParentElement,
    Styled, div, prelude::*, px,
};
use yare_lsp::LspSeverity;
use yare_workbench::state::BottomPanelTab;

use crate::elements::terminal::{
    TerminalElement, TerminalInputTarget, extract_terminal_selection, reset_scrollback,
    select_all_visible,
};
use crate::model::{ModelCallback, WorkbenchModel};
use crate::theme::GpuiPalette;

pub fn render_bottom_panel(
    model: &Entity<WorkbenchModel>,
    terminal_target: &Entity<TerminalInputTarget>,
    pal: GpuiPalette,
    cx: &App,
) -> impl IntoElement {
    let st = model.read(cx);
    let active_tab = st.wb.bottom_panel_tab;
    let (errs, warns) = st.wb.diagnostic_counts();
    let total_probs = errs + warns;
    let ref_count = st.wb.references.len();
    let connected = st.wb.connection_info.is_some();
    let mono = st.font_family.clone();

    let tab_btn = |id: &'static str, label: String, tab: BottomPanelTab| {
        let is_active = active_tab == tab;
        let m = model.clone();
        div()
            .id(id)
            .relative()
            .h(px(26.0))
            .px(px(6.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .text_size(px(11.0))
            .font_weight(if is_active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(if is_active {
                pal.text_bright
            } else {
                pal.text_secondary
            })
            .hover(move |s| s.text_color(pal.text_bright))
            .child(label)
            .when(is_active, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(2.0))
                        .bg(pal.accent_blue),
                )
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m.update(cx, |st, cx| {
                    st.wb.bottom_panel_tab = tab;
                    cx.notify();
                });
            })
    };

    let prob_label = if total_probs > 0 {
        format!("PROBLEMS ({total_probs})")
    } else {
        "PROBLEMS".to_string()
    };
    let ref_label = if ref_count > 0 {
        format!("REFERENCES ({ref_count})")
    } else {
        "REFERENCES".to_string()
    };

    // Terminal session strip controls (shown when Terminal tab is active)
    let mut term_controls: Vec<AnyElement> = Vec::new();
    if active_tab == BottomPanelTab::Terminal {
        let active_term = st.wb.active_terminal;
        for (idx, term) in st.wb.terminals.iter().enumerate() {
            let is_sel = active_term == Some(idx);
            let title = if term.exited {
                format!("{} (exited)", term.title)
            } else {
                term.title.clone()
            };
            let m_sel = model.clone();
            let m_cls = model.clone();
            let term_focus = terminal_target.read(cx).focus_handle.clone();
            term_controls.push(
                div()
                    .px(px(6.0))
                    .h(px(20.0))
                    .rounded(px(3.0))
                    .bg(if is_sel {
                        pal.bg_list_active
                    } else {
                        gpui::Hsla::transparent_black()
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id(("bp_term_sel", idx))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(if is_sel {
                                pal.text_bright
                            } else {
                                pal.text_secondary
                            })
                            .child(title)
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                m_sel.update(cx, |st, cx| {
                                    st.wb.active_terminal = Some(idx);
                                    cx.notify();
                                });
                                window.focus(&term_focus, cx);
                            }),
                    )
                    .child(
                        div()
                            .id(("bp_term_close", idx))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(pal.text_muted)
                            .hover(move |s| s.text_color(pal.accent_red))
                            .child("×")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                m_cls.update(cx, |st, cx| {
                                    if idx < st.wb.terminals.len() {
                                        st.wb.terminals[idx].writer.close();
                                        st.wb.terminals.remove(idx);
                                        if st.wb.terminals.is_empty() {
                                            st.wb.active_terminal = None;
                                        } else {
                                            st.wb.active_terminal =
                                                Some(idx.min(st.wb.terminals.len() - 1));
                                        }
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .into_any_element(),
            );
        }

        if let Some(aidx) = active_term.filter(|&i| i < st.wb.terminals.len()) {
            let has_sel = st.wb.terminals[aidx]
                .selection
                .is_some_and(|s| !s.is_empty());
            let sb_off = st.wb.terminals[aidx].scrollback_offset;
            if has_sel {
                let m_cp = model.clone();
                term_controls.push(
                    div()
                        .id("bp_term_copy")
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.bg_hover))
                        .text_size(px(11.0))
                        .text_color(pal.accent_cyan)
                        .child("Copy")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_cp.update(cx, |st, cx| {
                                if let Some(i) = st.wb.active_terminal
                                    && let Some(t) = st.wb.terminals.get_mut(i)
                                    && let Some(sel) = t.selection.take()
                                {
                                    let txt = extract_terminal_selection(&mut t.parser, sel);
                                    if !txt.is_empty() {
                                        cx.write_to_clipboard(ClipboardItem::new_string(txt));
                                    }
                                    t.selecting = false;
                                }
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                );
            }
            if sb_off > 0 {
                let m_bot = model.clone();
                term_controls.push(
                    div()
                        .id("bp_term_bottom")
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.bg_hover))
                        .text_size(px(11.0))
                        .text_color(pal.accent_amber)
                        .child(format!("↑ {sb_off} · Bottom"))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            m_bot.update(cx, |st, cx| {
                                if let Some(i) = st.wb.active_terminal
                                    && let Some(t) = st.wb.terminals.get_mut(i)
                                {
                                    reset_scrollback(t);
                                }
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                );
            }
        }

        if connected {
            let m_new = model.clone();
            term_controls.push(
                div()
                    .id("bp_term_new")
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(3.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                    .text_size(px(11.0))
                    .text_color(pal.text_primary)
                    .child("+ New Shell")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_new.update(cx, |st, cx| {
                            let cwd = if st.wb.remote_tree.root_dir.is_empty() {
                                None
                            } else {
                                Some(st.wb.remote_tree.root_dir.clone())
                            };
                            st.wb.spawn_terminal(cwd, None);
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        }
    }

    let m_hide = model.clone();

    // Panel body
    let body: AnyElement = match active_tab {
        BottomPanelTab::Problems => render_problems_body(model, pal, &mono, cx),
        BottomPanelTab::References => render_references_body(model, pal, &mono, cx),
        BottomPanelTab::Terminal => render_terminal_body(model, terminal_target, pal, cx),
    };

    div()
        .w_full()
        .h_full()
        .bg(pal.bg_chrome)
        .flex()
        .flex_col()
        // Header strip
        .child(
            div()
                .w_full()
                .h(px(28.0))
                .flex_none()
                .px(px(10.0))
                .border_b_1()
                .border_color(pal.border_subtle)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(tab_btn("bp_tab_prob", prob_label, BottomPanelTab::Problems))
                        .child(tab_btn("bp_tab_ref", ref_label, BottomPanelTab::References))
                        .child(tab_btn(
                            "bp_tab_term",
                            "TERMINAL".to_string(),
                            BottomPanelTab::Terminal,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .children(term_controls)
                        .child(
                            div()
                                .id("bp_close_panel")
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                                .text_size(px(13.0))
                                .text_color(pal.text_secondary)
                                .child("×")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_hide.update(cx, |st, cx| {
                                        st.wb.terminal_visible = false;
                                        cx.notify();
                                    });
                                }),
                        ),
                ),
        )
        // Body
        .child(div().flex_1().w_full().min_h_0().flex().child(body))
}

fn render_problems_body(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    mono: &gpui::SharedString,
    cx: &App,
) -> AnyElement {
    let problems = model.read(cx).wb.collect_problem_entries();
    if problems.is_empty() {
        return div()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(pal.text_muted)
            .child("No problems have been detected in the workspace.")
            .into_any_element();
    }

    let mut rows: Vec<AnyElement> = Vec::new();
    let mut uid = 0usize;
    for item in problems {
        let d = &item.diagnostic;
        let (icon, icon_color) = match d.severity {
            LspSeverity::Error => ("✕", pal.accent_red),
            LspSeverity::Warning => ("▲", pal.accent_amber),
            LspSeverity::Information => ("ℹ", pal.accent_blue),
            LspSeverity::Hint => ("·", pal.text_muted),
        };
        let file_name = item.path.rsplit(['/', '\\']).next().unwrap_or(&item.path);
        let loc = format!(
            "{file_name} [{}, {}]",
            d.range.start.line + 1,
            d.range.start.character + 1
        );
        let first_line = d.message.lines().next().unwrap_or(&d.message);
        let src_tag = d
            .source
            .as_deref()
            .map(|s| format!("  ({s})"))
            .unwrap_or_default();

        let p_jump = item.path.clone();
        let is_rem = item.is_remote;
        let line = d.range.start.line as usize;
        let col = d.range.start.character as usize;
        let m = model.clone();
        let row_id = uid;
        uid += 1;

        rows.push(
            div()
                .id(("prob_row", row_id))
                .w_full()
                .h(px(22.0))
                .px(px(10.0))
                .rounded(px(2.0))
                .hover(move |s| s.bg(pal.bg_hover))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(div().text_size(px(11.0)).text_color(icon_color).child(icon))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(11.5))
                        .text_color(pal.text_primary)
                        .child(format!("{first_line}{src_tag}")),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(10.5))
                        .text_color(pal.text_secondary)
                        .child(loc),
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m.update(cx, |st, cx| {
                        st.wb.extension_detail = None;
                        st.wb.jump_to_location(p_jump.clone(), is_rem, line, col);
                        st.wb.pending_editor_focus = true;
                        cx.notify();
                    });
                })
                .into_any_element(),
        );

        for rel in &d.related {
            let rel_path = yare_lsp::uri_to_path(&rel.location.uri, item.is_remote);
            let rel_file = rel_path.rsplit(['/', '\\']).next().unwrap_or(&rel_path);
            let rel_loc = format!(
                "{rel_file} [{}, {}]",
                rel.location.range.start.line + 1,
                rel.location.range.start.character + 1
            );
            let rel_msg = rel.message.lines().next().unwrap_or(&rel.message).to_string();
            let rp_clone = rel_path.clone();
            let rl = rel.location.range.start.line as usize;
            let rc = rel.location.range.start.character as usize;
            let m_rel = model.clone();
            let rel_id = uid;
            uid += 1;

            rows.push(
                div()
                    .id(("prob_rel_row", rel_id))
                    .w_full()
                    .h(px(20.0))
                    .pl(px(26.0))
                    .pr(px(10.0))
                    .rounded(px(2.0))
                    .hover(move |s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(11.0))
                            .text_color(pal.text_secondary)
                            .child(format!("↳ {rel_msg}")),
                    )
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(10.0))
                            .text_color(pal.text_muted)
                            .child(rel_loc),
                    )
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m_rel.update(cx, |st, cx| {
                            st.wb.extension_detail = None;
                            st.wb.jump_to_location(rp_clone.clone(), is_rem, rl, rc);
                            st.wb.pending_editor_focus = true;
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        }
    }

    div()
        .id("yare_problems_scroll")
        .flex_1()
        .w_full()
        .h_full()
        .overflow_y_scroll()
        .p(px(4.0))
        .flex()
        .flex_col()
        .gap(px(1.0))
        .children(rows)
        .into_any_element()
}

fn render_references_body(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    mono: &gpui::SharedString,
    cx: &App,
) -> AnyElement {
    let st = model.read(cx);
    if st.wb.references.is_empty() {
        return div()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(pal.text_muted)
            .child("Press Shift+F12 on a symbol to find references across the workspace.")
            .into_any_element();
    }

    let title = st.wb.references_title.clone();
    let count = st.wb.references.len();
    let rows: Vec<AnyElement> = st
        .wb
        .references
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            let file = entry
                .path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&entry.path)
                .to_string();
            let path_disp = entry.path.clone();
            let p_jump = entry.path.clone();
            let is_rem = entry.is_remote;
            let line = entry.line;
            let col = entry.column;
            let m = model.clone();

            div()
                .id(("ref_row", i))
                .w_full()
                .h(px(22.0))
                .px(px(10.0))
                .rounded(px(2.0))
                .hover(move |s| s.bg(pal.bg_hover))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .w(px(170.0))
                        .flex_none()
                        .overflow_hidden()
                        .font_family(mono.clone())
                        .text_size(px(11.5))
                        .text_color(pal.text_primary)
                        .child(file),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .font_family(mono.clone())
                        .text_size(px(10.5))
                        .text_color(pal.text_muted)
                        .child(path_disp),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(10.5))
                        .text_color(pal.accent_blue)
                        .child(format!("[{}, {}]", line + 1, col + 1)),
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m.update(cx, |st, cx| {
                        st.wb.extension_detail = None;
                        st.wb.jump_to_location(p_jump.clone(), is_rem, line, col);
                        st.wb.pending_editor_focus = true;
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    div()
        .flex_1()
        .w_full()
        .h_full()
        .p(px(6.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .when(!title.is_empty(), |el| {
            el.child(
                div()
                    .px(px(6.0))
                    .text_size(px(11.0))
                    .text_color(pal.text_secondary)
                    .child(format!("{title} ({count} results)")),
            )
        })
        .child(
            div()
                .id("yare_references_scroll")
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
}

fn render_terminal_body(
    model: &Entity<WorkbenchModel>,
    terminal_target: &Entity<TerminalInputTarget>,
    pal: GpuiPalette,
    cx: &App,
) -> AnyElement {
    let st = model.read(cx);
    let connected = st.wb.connection_info.is_some();
    let has_active = st
        .wb
        .active_terminal
        .is_some_and(|i| i < st.wb.terminals.len());

    if !has_active {
        let m = model.clone();
        return div()
            .flex_1()
            .h_full()
            .bg(pal.bg_terminal)
            .flex()
            .items_center()
            .justify_center()
            .child(if connected {
                div()
                    .id("bp_open_pty_btn")
                    .px(px(14.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .hover(move |s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(pal.text_primary)
                    .child("Open Remote Shell (PTY)")
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        m.update(cx, |st, cx| {
                            let cwd = if st.wb.remote_tree.root_dir.is_empty() {
                                None
                            } else {
                                Some(st.wb.remote_tree.root_dir.clone())
                            };
                            st.wb.spawn_terminal(cwd, None);
                            cx.notify();
                        });
                    })
                    .into_any_element()
            } else {
                div()
                    .text_size(px(12.0))
                    .text_color(pal.text_muted)
                    .child("Connect to a remote host to launch an interactive PTY shell.")
                    .into_any_element()
            })
            .into_any_element();
    }

    let term_focus = terminal_target.read(cx).focus_handle.clone();
    let t_down_l = terminal_target.clone();
    let t_down_r = terminal_target.clone();
    let t_move = terminal_target.clone();
    let t_up = terminal_target.clone();
    let t_up_out = terminal_target.clone();
    let t_scroll = terminal_target.clone();
    let t_key = terminal_target.clone();

    div()
        .id("yare_terminal_host_box")
        .flex_1()
        .w_full()
        .h_full()
        .track_focus(&term_focus)
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            t_down_l.update(cx, |t, cx| t.handle_mouse_down(ev, window, cx));
        })
        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
            cx.stop_propagation();
            t_down_r.update(cx, |t, cx| t.handle_mouse_down(ev, window, cx));
        })
        .on_mouse_move(move |ev, window, cx| {
            t_move.update(cx, |t, cx| t.handle_mouse_move(ev, window, cx));
        })
        .on_mouse_up(MouseButton::Left, move |ev, window, cx| {
            t_up.update(cx, |t, cx| t.handle_mouse_up(ev, window, cx));
        })
        .on_mouse_up_out(MouseButton::Left, move |ev, window, cx| {
            t_up_out.update(cx, |t, cx| t.handle_mouse_up(ev, window, cx));
        })
        .on_scroll(move |ev, window, cx| {
            t_scroll.update(cx, |t, cx| t.handle_scroll(ev, window, cx));
        })
        .on_key_down(move |ev, window, cx| {
            t_key.update(cx, |t, cx| t.handle_key_down(ev, window, cx));
        })
        .child(TerminalElement {
            model: model.clone(),
            input_target: terminal_target.clone(),
        })
        .into_any_element()
}

pub fn render_terminal_context_menu(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let pos = st.terminal_context?;
    let active_idx = st.wb.active_terminal?;
    let term = st.wb.terminals.get(active_idx)?;
    let has_sel = term.selection.is_some_and(|s| !s.is_empty());

    let item = |id: &'static str,
                label: &'static str,
                enabled: bool,
                on_click: ModelCallback|
     -> AnyElement {
        let m = model.clone();
        let mut el = div()
            .id(id)
            .w_full()
            .h(px(24.0))
            .px(px(10.0))
            .rounded(px(3.0))
            .flex()
            .items_center()
            .text_size(px(12.0))
            .text_color(if enabled {
                pal.text_primary
            } else {
                pal.text_muted
            })
            .child(label);
        if enabled {
            el = el
                .cursor_pointer()
                .hover(move |s| s.bg(pal.bg_list_active))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    m.update(cx, |st, cx| {
                        st.terminal_context = None;
                        on_click(st, cx);
                        cx.notify();
                    });
                });
        }
        el.into_any_element()
    };

    let mut rows = vec![
        item(
            "term_ctx_copy",
            "Copy (Ctrl+C)",
            has_sel,
            Box::new(|st, cx| {
                if let Some(i) = st.wb.active_terminal
                    && let Some(t) = st.wb.terminals.get_mut(i)
                    && let Some(sel) = t.selection.take()
                {
                    let text = extract_terminal_selection(&mut t.parser, sel);
                    if !text.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    t.selecting = false;
                }
            }),
        ),
        item(
            "term_ctx_copy_vis",
            "Copy Visible Screen",
            true,
            Box::new(|st, cx| {
                if let Some(i) = st.wb.active_terminal
                    && let Some(t) = st.wb.terminals.get(i)
                {
                    let dump = t.parser.screen().contents();
                    if !dump.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(dump));
                    }
                }
            }),
        ),
        item(
            "term_ctx_sel_all",
            "Select All Visible",
            true,
            Box::new(|st, _| {
                if let Some(i) = st.wb.active_terminal
                    && let Some(t) = st.wb.terminals.get_mut(i)
                {
                    select_all_visible(t);
                }
            }),
        ),
    ];
    if has_sel {
        rows.push(item(
            "term_ctx_clear",
            "Clear Selection",
            true,
            Box::new(|st, _| {
                if let Some(i) = st.wb.active_terminal
                    && let Some(t) = st.wb.terminals.get_mut(i)
                {
                    t.selection = None;
                    t.selecting = false;
                }
            }),
        ));
    }

    Some(
        div()
            .id("yare_term_context_menu")
            .absolute()
            .left(pos.x - st.frame_inset.x)
            .top(pos.y - st.frame_inset.y)
            .min_w(px(165.0))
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
