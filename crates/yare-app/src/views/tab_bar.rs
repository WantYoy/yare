use std::time::Instant;

use gpui::{
    AnyElement, App, Entity, FocusHandle, IntoElement, MouseButton, ParentElement, Styled, div,
    prelude::*, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::Input;
use yare_syntax::GrammarBackend;
use yare_workbench::state::TabSource;

use crate::inputs::{InputRegistry, run_live_find};
use crate::model::WorkbenchModel;
use crate::theme::GpuiPalette;

pub fn render_tab_bar(
    model: &Entity<WorkbenchModel>,
    editor_focus: &FocusHandle,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    if st.wb.tabs.is_empty() {
        return None;
    }

    let active_idx = st.wb.active_tab;
    let tab_items: Vec<AnyElement> = st
        .wb
        .tabs
        .iter()
        .enumerate()
        .map(|(idx, tab)| {
            let is_active = active_idx == Some(idx);
            let is_remote = tab.source.is_remote();
            let dirty = tab.dirty;
            let has_lang = tab.language_id.is_some();
            let title = if tab.saving {
                format!("{} (saving...)", tab.title)
            } else {
                tab.title.clone()
            };
            let m_sel = model.clone();
            let m_mid = model.clone();
            let m_close = model.clone();
            let focus = editor_focus.clone();

            div()
                .id(("yare_tab", idx))
                .relative()
                .flex_none()
                .h(px(34.0))
                .min_w(px(96.0))
                .max_w(px(240.0))
                .px(px(10.0))
                .bg(if is_active {
                    pal.bg_editor
                } else {
                    pal.bg_tab_inactive
                })
                .border_r_1()
                .border_b_1()
                .border_color(pal.border_subtle)
                .when(is_active, |el| el.border_b_0())
                .hover(move |s| {
                    if is_active {
                        s
                    } else {
                        s.bg(pal.bg_hover)
                    }
                })
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when(is_active, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(2.0))
                            .bg(if is_remote {
                                pal.accent_remote
                            } else {
                                pal.accent_blue
                            }),
                    )
                })
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(if has_lang {
                            pal.accent_cyan
                        } else {
                            pal.text_muted
                        })
                        .child("▤"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(12.0))
                        .text_color(if dirty {
                            pal.accent_amber
                        } else if is_active {
                            pal.text_bright
                        } else {
                            pal.text_secondary
                        })
                        .child(title),
                )
                .child(
                    div()
                        .id(("yare_tab_close", idx))
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded(px(3.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                        .text_size(px(12.0))
                        .text_color(if dirty {
                            pal.text_primary
                        } else {
                            pal.text_secondary
                        })
                        .child(if dirty { "●" } else { "×" })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            m_close.update(cx, |st, cx| {
                                st.wb.request_close_tab(idx);
                                cx.notify();
                            });
                        }),
                )
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    m_sel.update(cx, |st, cx| {
                        st.wb.extension_detail = None;
                        st.wb.active_tab = Some(idx);
                        cx.notify();
                    });
                    window.focus(&focus, cx);
                })
                .on_mouse_down(MouseButton::Middle, move |_, _, cx| {
                    m_mid.update(cx, |st, cx| {
                        st.wb.request_close_tab(idx);
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    let m_new = model.clone();
    let focus_new = editor_focus.clone();

    Some(
        div()
            .w_full()
            .h(px(34.0))
            .flex_none()
            .bg(pal.bg_chrome)
            .flex()
            .flex_row()
            .items_center()
            .child(
                div()
                    .id("yare_tab_strip_scroll")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .flex()
                    .flex_row()
                    .items_center()
                    .children(tab_items)
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .border_b_1()
                            .border_color(pal.border_subtle),
                    ),
            )
            .child(
                div()
                    .id("yare_tab_new_btn")
                    .w(px(32.0))
                    .h(px(34.0))
                    .flex_none()
                    .border_b_1()
                    .border_color(pal.border_subtle)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                    .text_size(px(15.0))
                    .text_color(pal.text_secondary)
                    .child("+")
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        m_new.update(cx, |st, cx| {
                            st.wb.extension_detail = None;
                            st.wb.create_untitled_tab();
                            cx.notify();
                        });
                        window.focus(&focus_new, cx);
                    }),
            )
            .into_any_element(),
    )
}

pub fn render_breadcrumb_bar(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let idx = st.wb.active_tab?;
    let tab = st.wb.tabs.get(idx)?;
    let wrap_lines = st.wb.config.editor.wrap_lines;
    let remote_label = st.wb.connection_info.as_ref().map(|i| i.label.clone());

    let (origin_tag, origin_color) = match &tab.source {
        TabSource::Remote(_) => (
            remote_label.unwrap_or_else(|| "Remote".to_string()),
            pal.accent_cyan,
        ),
        TabSource::Local(_) => ("Local".to_string(), pal.text_secondary),
        TabSource::Untitled { .. } => ("Scratch".to_string(), pal.accent_amber),
    };

    let segments: Vec<String> = tab
        .path
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let start = segments.len().saturating_sub(4);

    let mut crumbs: Vec<AnyElement> = vec![
        div()
            .text_size(px(11.0))
            .text_color(origin_color)
            .child(origin_tag)
            .into_any_element(),
        div()
            .text_size(px(11.0))
            .text_color(pal.text_muted)
            .child("›")
            .into_any_element(),
    ];
    if start > 0 {
        crumbs.push(
            div()
                .text_size(px(11.0))
                .text_color(pal.text_muted)
                .child("… ›")
                .into_any_element(),
        );
    }
    for (i, seg) in segments[start..].iter().enumerate() {
        let is_last = start + i + 1 == segments.len();
        crumbs.push(
            div()
                .text_size(px(11.0))
                .text_color(if is_last {
                    pal.text_primary
                } else {
                    pal.text_secondary
                })
                .child(seg.clone())
                .into_any_element(),
        );
        if !is_last {
            crumbs.push(
                div()
                    .text_size(px(11.0))
                    .text_color(pal.text_muted)
                    .child("›")
                    .into_any_element(),
            );
        }
    }

    let m_fold = model.clone();
    let m_unfold = model.clone();
    let m_wrap = model.clone();

    Some(
        div()
            .w_full()
            .h(px(24.0))
            .flex_none()
            .px(px(12.0))
            .bg(pal.bg_editor)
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
                    .gap(px(5.0))
                    .overflow_hidden()
                    .children(crumbs),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("bc_fold_all")
                            .px(px(4.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                            .text_size(px(11.0))
                            .text_color(pal.text_secondary)
                            .child("Fold All")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_fold.update(cx, |st, cx| {
                                    if let Some(i) = st.wb.active_tab
                                        && let Some(t) = st.wb.tabs.get_mut(i)
                                    {
                                        let _ = t.editor.fold_all();
                                        t.render_model = None;
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .id("bc_unfold_all")
                            .px(px(4.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                            .text_size(px(11.0))
                            .text_color(pal.text_secondary)
                            .child("Unfold")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_unfold.update(cx, |st, cx| {
                                    if let Some(i) = st.wb.active_tab
                                        && let Some(t) = st.wb.tabs.get_mut(i)
                                    {
                                        let _ = t.editor.unfold_all();
                                        t.render_model = None;
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .id("bc_toggle_wrap")
                            .px(px(4.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                            .text_size(px(11.0))
                            .text_color(if wrap_lines {
                                pal.text_bright
                            } else {
                                pal.text_secondary
                            })
                            .child(if wrap_lines { "Wrap: On" } else { "Wrap: Off" })
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_wrap.update(cx, |st, cx| {
                                    st.wb.toggle_word_wrap();
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .into_any_element(),
    )
}

pub fn render_highlighter_conflict_banner(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let idx = st.wb.active_tab?;
    let tab = st.wb.tabs.get(idx)?;
    if !tab.grammar_conflict_unresolved || tab.grammar_candidates.len() < 2 {
        return None;
    }

    let candidates = tab.grammar_candidates.clone();
    let count = candidates.len();
    let mut buttons: Vec<AnyElement> = candidates
        .into_iter()
        .enumerate()
        .map(|(i, cand)| {
            let is_sl = cand.engine == GrammarBackend::SweetLine;
            let fill = if is_sl {
                pal.accent_remote
            } else {
                pal.accent_blue
            };
            let gid = cand.id.clone();
            let label = cand.display_label();
            let m = model.clone();
            div()
                .id(("hl_conflict_btn", i))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .bg(fill)
                .cursor_pointer()
                .text_size(px(11.0))
                .text_color(pal.text_on_accent)
                .child(label)
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    m.update(cx, |st, cx| {
                        st.wb.select_grammar_for_tab(idx, Some(gid.clone()));
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    let m_off = model.clone();
    buttons.push(
        div()
            .id("hl_conflict_plain")
            .px(px(8.0))
            .py(px(2.0))
            .rounded(px(3.0))
            .bg(pal.bg_chrome)
            .border_1()
            .border_color(pal.border_strong)
            .cursor_pointer()
            .text_size(px(11.0))
            .text_color(pal.text_secondary)
            .child("Plain Text")
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_off.update(cx, |st, cx| {
                    st.wb.select_grammar_for_tab(idx, None);
                    cx.notify();
                });
            })
            .into_any_element(),
    );

    Some(
        div()
            .w_full()
            .flex_none()
            .px(px(12.0))
            .py(px(5.0))
            .bg(pal.bg_elevated)
            .border_b_1()
            .border_color(pal.accent_amber)
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(pal.accent_amber)
                    .child(format!(
                        "⚠ {count} highlight plugins match this file — choose one:"
                    )),
            )
            .children(buttons)
            .into_any_element(),
    )
}

pub fn render_find_bar(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    if !st.wb.find_bar.open || st.wb.active_tab.is_none() {
        return None;
    }

    let opts = st.wb.find_bar.options;
    let show_replace = st.wb.find_bar.show_replace;
    let counter = st.wb.find_bar.last_state.as_ref().map(|s| {
        if s.match_count == 0 {
            "0 matches".to_string()
        } else {
            format!("{}/{}", s.current_index + 1, s.match_count)
        }
    });

    let toggle_opt = |id: &'static str,
                      label: &'static str,
                      active: bool,
                      mutate: fn(&mut WorkbenchModel)| {
        let m = model.clone();
        div()
            .id(id)
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(3.0))
            .cursor_pointer()
            .bg(if active {
                pal.bg_list_active
            } else {
                pal.bg_chrome
            })
            .border_1()
            .border_color(if active {
                pal.accent_blue
            } else {
                pal.border_subtle
            })
            .text_size(px(11.0))
            .text_color(if active {
                pal.text_bright
            } else {
                pal.text_secondary
            })
            .child(label)
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m.update(cx, |st, cx| {
                    mutate(st);
                    run_live_find(st, cx);
                    cx.notify();
                });
            })
    };

    let m_prev = model.clone();
    let m_next = model.clone();
    let m_rep_toggle = model.clone();
    let m_close = model.clone();
    let m_rep_one = model.clone();
    let m_rep_all = model.clone();

    Some(
        div()
            .w_full()
            .flex_none()
            .px(px(10.0))
            .py(px(6.0))
            .bg(pal.bg_elevated)
            .border_b_1()
            .border_color(pal.border_strong)
            .flex()
            .flex_col()
            .gap(px(5.0))
            // Row 1: Find
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w(px(38.0))
                            .text_size(px(11.5))
                            .text_color(pal.text_secondary)
                            .child("Find:"),
                    )
                    .child(
                        div()
                            .w(px(230.0))
                            .child(Input::new(&inputs.find_query).xsmall()),
                    )
                    .child(toggle_opt("find_case", "Aa", opts.case_sensitive, |st| {
                        st.wb.find_bar.options.case_sensitive =
                            !st.wb.find_bar.options.case_sensitive;
                    }))
                    .child(toggle_opt("find_word", "W", opts.whole_word, |st| {
                        st.wb.find_bar.options.whole_word = !st.wb.find_bar.options.whole_word;
                    }))
                    .child(toggle_opt("find_regex", ".*", opts.use_regex, |st| {
                        st.wb.find_bar.options.use_regex = !st.wb.find_bar.options.use_regex;
                    }))
                    .child(
                        div()
                            .id("find_prev")
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(pal.bg_chrome)
                            .border_1()
                            .border_color(pal.border_subtle)
                            .hover(move |s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(pal.text_primary)
                            .child("Prev")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_prev.update(cx, |st, cx| {
                                    let mut measurer = st.measurer(cx);
                                    if let Some(i) = st.wb.active_tab
                                        && let Some(t) = st.wb.tabs.get_mut(i)
                                    {
                                        let _ = t.editor.find_previous_search_match(&mut measurer);
                                        st.wb.find_bar.last_state = t.editor.search_state().ok();
                                        t.render_model = None;
                                        t.ensure_cursor_comfort = true;
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .id("find_next")
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(pal.bg_chrome)
                            .border_1()
                            .border_color(pal.border_subtle)
                            .hover(move |s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(pal.text_primary)
                            .child("Next")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_next.update(cx, |st, cx| {
                                    let mut measurer = st.measurer(cx);
                                    if let Some(i) = st.wb.active_tab
                                        && let Some(t) = st.wb.tabs.get_mut(i)
                                    {
                                        let _ = t.editor.find_next_search_match(&mut measurer);
                                        st.wb.find_bar.last_state = t.editor.search_state().ok();
                                        t.render_model = None;
                                        t.ensure_cursor_comfort = true;
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .when_some(counter, |el, c| {
                        el.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(pal.text_secondary)
                                .child(c),
                        )
                    })
                    .child(
                        div()
                            .id("find_toggle_replace")
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(if show_replace {
                                pal.bg_list_active
                            } else {
                                pal.bg_chrome
                            })
                            .border_1()
                            .border_color(pal.border_subtle)
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(pal.text_primary)
                            .child("Replace")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_rep_toggle.update(cx, |st, cx| {
                                    st.wb.find_bar.show_replace = !st.wb.find_bar.show_replace;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .id("find_close")
                            .ml_auto()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .hover(move |s| s.bg(pal.bg_hover).text_color(pal.text_bright))
                            .cursor_pointer()
                            .text_size(px(13.0))
                            .text_color(pal.text_secondary)
                            .child("×")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                m_close.update(cx, |st, cx| {
                                    st.wb.find_bar.open = false;
                                    st.wb.find_bar.last_state = None;
                                    if let Some(i) = st.wb.active_tab
                                        && let Some(t) = st.wb.tabs.get_mut(i)
                                    {
                                        let _ = t.editor.clear_search();
                                        t.render_model = None;
                                    }
                                    cx.notify();
                                });
                            }),
                    ),
            )
            // Row 2: Replace
            .when(show_replace, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .w(px(38.0))
                                .text_size(px(11.5))
                                .text_color(pal.text_secondary)
                                .child("With:"),
                        )
                        .child(
                            div()
                                .w(px(230.0))
                                .child(Input::new(&inputs.find_replace).xsmall()),
                        )
                        .child(
                            div()
                                .id("find_replace_one")
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(pal.bg_chrome)
                                .border_1()
                                .border_color(pal.border_subtle)
                                .hover(move |s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(pal.text_primary)
                                .child("Replace")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_rep_one.update(cx, |st, cx| {
                                        let mut measurer = st.measurer(cx);
                                        let rep = st.wb.find_bar.replace_with.clone();
                                        if let Some(i) = st.wb.active_tab
                                            && let Some(t) = st.wb.tabs.get_mut(i)
                                        {
                                            if let Ok(res) = t
                                                .editor
                                                .replace_current_search_match(&rep, &mut measurer)
                                                && !res.text_changes.is_empty()
                                            {
                                                t.dirty = true;
                                                t.needs_highlight = true;
                                                t.last_edit_at = Some(Instant::now());
                                                t.lsp_dirty_sync = true;
                                                t.last_lsp_edit_at = Some(Instant::now());
                                                t.pending_text_changes
                                                    .extend(res.text_changes.iter().cloned());
                                                t.pending_lsp_changes
                                                    .extend(res.text_changes.iter().cloned());
                                            }
                                            st.wb.find_bar.last_state =
                                                t.editor.search_state().ok();
                                            t.render_model = None;
                                            t.ensure_cursor_comfort = true;
                                        }
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .id("find_replace_all")
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(pal.bg_chrome)
                                .border_1()
                                .border_color(pal.border_subtle)
                                .hover(move |s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(pal.text_primary)
                                .child("Replace All")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    m_rep_all.update(cx, |st, cx| {
                                        let mut measurer = st.measurer(cx);
                                        let rep = st.wb.find_bar.replace_with.clone();
                                        if let Some(i) = st.wb.active_tab
                                            && let Some(t) = st.wb.tabs.get_mut(i)
                                        {
                                            if let Ok(res) = t
                                                .editor
                                                .replace_all_search_matches(&rep, &mut measurer)
                                                && !res.text_changes.is_empty()
                                            {
                                                t.dirty = true;
                                                t.needs_highlight = true;
                                                t.last_edit_at = Some(Instant::now());
                                                t.lsp_dirty_sync = true;
                                                t.last_lsp_edit_at = Some(Instant::now());
                                                t.pending_text_changes
                                                    .extend(res.text_changes.iter().cloned());
                                                t.pending_lsp_changes
                                                    .extend(res.text_changes.iter().cloned());
                                            }
                                            st.wb.find_bar.last_state =
                                                t.editor.search_state().ok();
                                            t.render_model = None;
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                )
            })
            .into_any_element(),
    )
}
