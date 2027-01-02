use gpui::{
    AnyElement, App, Entity, FontWeight, Hsla, IntoElement, MouseButton, ParentElement, Styled,
    div, prelude::*, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::Input;
use yare_lsp::{LspParameterLabel, LspSeverity, uri_to_path};
use yare_workbench::state::{
    CallHierarchyDirection, LspScope, extract_identifier_prefix,
};
use yare_workbench::theme::Rgba;

use crate::elements::sweet_editor::filter_completion_indices;
use crate::inputs::InputRegistry;
use crate::model::WorkbenchModel;
use crate::theme::{GpuiPalette, render_markdown_blocks, rgba_to_hsla};

/// Collects all active floating LSP popups and modals anchored inside the main window.
pub fn render_lsp_overlays(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Vec<AnyElement> {
    let mut overlays = Vec::new();
    if let Some(el) = render_completion_popup(model, pal, cx) {
        overlays.push(el);
    }
    if let Some(el) = render_hover_popup(model, pal, cx) {
        overlays.push(el);
    }
    if let Some(el) = render_signature_help_popup(model, pal, cx) {
        overlays.push(el);
    }
    if let Some(el) = render_code_action_popup(model, pal, cx) {
        overlays.push(el);
    }
    if let Some(el) = render_rename_modal(model, inputs, pal, cx) {
        overlays.push(el);
    }
    if let Some(el) = render_symbol_outline_modal(model, inputs, pal, cx) {
        overlays.push(el);
    }
    if let Some(el) = render_workspace_symbol_modal(model, inputs, pal, cx) {
        overlays.push(el);
    }
    if let Some(el) = render_call_hierarchy_modal(model, pal, cx) {
        overlays.push(el);
    }
    overlays
}

fn render_completion_popup(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let active_idx = st.wb.active_tab?;
    let tab = st.wb.tabs.get(active_idx)?;
    if !st.wb.completion.open || st.wb.completion.tab_path != tab.path {
        return None;
    }
    let bounds = st.last_editor_bounds?;
    let prefix = extract_identifier_prefix(tab);
    let visible = filter_completion_indices(&st.wb.completion.items, &prefix);
    if visible.is_empty() {
        return None;
    }

    let selected = st.wb.completion.selected.min(visible.len() - 1);
    let (cx_rel, cy_rel, ch) = tab.editor.cursor_rect();
    let line_h = ch.max(st.wb.config.editor.font_size * 1.35);
    let b_min_x = f32::from(bounds.origin.x - st.frame_inset.x);
    let b_min_y = f32::from(bounds.origin.y - st.frame_inset.y);
    let b_max_x = b_min_x + f32::from(bounds.size.width);
    let b_max_y = b_min_y + f32::from(bounds.size.height);
    let left = (b_min_x + cx_rel).clamp(b_min_x + 8.0, (b_max_x - 360.0).max(b_min_x + 8.0));
    let top = (b_min_y + cy_rel + line_h + 2.0)
        .min((b_max_y - 240.0).max(b_min_y + 8.0));
    let mono = st.font_family.clone();

    let rows: Vec<AnyElement> = visible
        .iter()
        .take(40)
        .enumerate()
        .map(|(vis_idx, &item_idx)| {
            let item = &st.wb.completion.items[item_idx];
            let is_sel = vis_idx == selected;
            let badge_col = completion_kind_color(item.kind.unwrap_or(0), pal);
            let detail = item
                .detail
                .as_deref()
                .map(|d| d.chars().take(26).collect::<String>());
            let item_clone = item.clone();
            let m = model.clone();

            div()
                .id(("lsp_comp_row", vis_idx))
                .w_full()
                .h(px(22.0))
                .px(px(6.0))
                .rounded(px(2.0))
                .bg(if is_sel {
                    pal.bg_list_active
                } else {
                    Hsla::transparent_black()
                })
                .hover(move |s| {
                    if is_sel {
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
                .child(
                    div()
                        .w(px(26.0))
                        .flex_none()
                        .font_family(mono.clone())
                        .text_size(px(9.5))
                        .text_color(badge_col)
                        .child(item.kind_badge()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .font_family(mono.clone())
                        .text_size(px(11.5))
                        .text_color(if is_sel {
                            pal.text_bright
                        } else {
                            pal.text_primary
                        })
                        .child(item.label.clone()),
                )
                .when_some(detail, |el, d| {
                    el.child(
                        div()
                            .max_w(px(130.0))
                            .overflow_hidden()
                            .text_size(px(10.0))
                            .text_color(pal.text_muted)
                            .child(d),
                    )
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    m.update(cx, |st, cx| {
                        st.wb.completion.open = false;
                        st.wb.apply_completion_item(active_idx, item_clone.clone());
                        st.wb.pending_editor_focus = true;
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    let doc_footer = visible.get(selected).and_then(|&idx| {
        let item = &st.wb.completion.items[idx];
        item.detail
            .as_deref()
            .or(item.documentation.as_deref())
            .map(|s| s.chars().take(180).collect::<String>())
    });

    Some(
        div()
            .id("yare_lsp_completion_popup")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(350.0))
            .p(px(4.0))
            .rounded(px(5.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_md()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("yare_lsp_comp_scroll")
                    .w_full()
                    .max_h(px(210.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .children(rows),
            )
            .when_some(doc_footer, |el, doc| {
                el.child(
                    div()
                        .mt(px(4.0))
                        .pt(px(4.0))
                        .px(px(6.0))
                        .border_t_1()
                        .border_color(pal.border_subtle)
                        .text_size(px(10.5))
                        .text_color(pal.text_secondary)
                        .child(doc),
                )
            })
            .into_any_element(),
    )
}

fn render_hover_popup(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let active_idx = st.wb.active_tab?;
    let tab = st.wb.tabs.get(active_idx)?;
    if !st.wb.hover.open || st.wb.hover.tab_path != tab.path {
        return None;
    }
    let bounds = st.last_editor_bounds?;
    let (px_rel, py_rel, ph) = tab.editor.position_rect(st.wb.hover.line, st.wb.hover.col);
    let line_h = ph.max(st.wb.config.editor.font_size * 1.35);
    let b_min_x = f32::from(bounds.origin.x - st.frame_inset.x);
    let b_min_y = f32::from(bounds.origin.y - st.frame_inset.y);
    let b_max_x = b_min_x + f32::from(bounds.size.width);
    let b_max_y = b_min_y + f32::from(bounds.size.height);

    let left = (b_min_x + px_rel).clamp(b_min_x + 8.0, (b_max_x - 460.0).max(b_min_x + 8.0));
    let below_top = b_min_y + py_rel + line_h + 4.0;
    let top = if below_top + 180.0 <= b_max_y {
        below_top
    } else {
        (b_min_y + py_rel - 180.0).max(b_min_y + 8.0)
    };

    let diag_rows: Vec<AnyElement> = st
        .wb
        .hover
        .diagnostics
        .iter()
        .map(|(sev, msg)| {
            let color = match sev {
                LspSeverity::Error => pal.accent_red,
                LspSeverity::Warning => pal.accent_amber,
                LspSeverity::Information => pal.accent_blue,
                LspSeverity::Hint => pal.text_secondary,
            };
            div()
                .text_size(px(11.5))
                .text_color(color)
                .child(msg.clone())
                .into_any_element()
        })
        .collect();

    let md_blocks = if !st.wb.hover.contents.is_empty() {
        render_markdown_blocks(&st.wb.hover.contents, pal, &st.font_family)
    } else {
        Vec::new()
    };

    let m_close = model.clone();

    Some(
        div()
            .id("yare_lsp_hover_popup")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(460.0))
            .max_w(px(520.0))
            .p(px(10.0))
            .rounded(px(5.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_md()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(pal.text_muted)
                            .child("Symbol / Diagnostics"),
                    )
                    .child(
                        div()
                            .id("lsp_hover_close")
                            .px(px(4.0))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(pal.text_secondary)
                            .hover(move |s| s.text_color(pal.text_bright))
                            .child("×")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                m_close.update(cx, |st, cx| {
                                    st.wb.hover.open = false;
                                    st.wb.hover.popup_rect = None;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .children(diag_rows)
            .when(!st.wb.hover.diagnostics.is_empty() && !md_blocks.is_empty(), |el| {
                el.child(div().w_full().h(px(1.0)).bg(pal.border_subtle))
            })
            .when(!md_blocks.is_empty(), |el| {
                el.child(
                    div()
                        .id("yare_lsp_hover_scroll")
                        .w_full()
                        .max_h(px(240.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .children(md_blocks),
                )
            })
            .into_any_element(),
    )
}

fn render_signature_help_popup(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let active_idx = st.wb.active_tab?;
    let tab = st.wb.tabs.get(active_idx)?;
    if !st.wb.signature_help.open || st.wb.signature_help.tab_path != tab.path {
        return None;
    }
    let help = st.wb.signature_help.help.as_ref()?;
    let sig = help.signatures.get(help.active_signature)?;
    let bounds = st.last_editor_bounds?;
    let (cx_rel, cy_rel, _) = tab.editor.cursor_rect();
    let b_min_x = f32::from(bounds.origin.x - st.frame_inset.x);
    let b_min_y = f32::from(bounds.origin.y - st.frame_inset.y);
    let b_max_x = b_min_x + f32::from(bounds.size.width);

    let left = (b_min_x + cx_rel).clamp(b_min_x + 8.0, (b_max_x - 460.0).max(b_min_x + 8.0));
    let top = (b_min_y + cy_rel - 64.0).max(b_min_y + 8.0);
    let mono = st.font_family.clone();

    let active_param = sig.parameters.get(help.active_parameter);
    let highlight_bytes: Option<(usize, usize)> = match active_param.map(|p| &p.label) {
        Some(LspParameterLabel::Offsets(s16, e16)) => {
            let s = utf16_to_byte(&sig.label, *s16 as usize);
            let e = utf16_to_byte(&sig.label, *e16 as usize);
            (s < e && e <= sig.label.len()).then_some((s, e))
        }
        Some(LspParameterLabel::Simple(needle)) if !needle.is_empty() => {
            sig.label.find(needle.as_str()).map(|s| (s, s + needle.len()))
        }
        _ => None,
    };

    let sig_line = if let Some((s, e)) = highlight_bytes {
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .font_family(mono.clone())
            .text_size(px(11.5))
            .when(s > 0, |el| {
                el.child(
                    div()
                        .text_color(pal.text_primary)
                        .child(sig.label[..s].to_string()),
                )
            })
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .underline()
                    .text_color(pal.accent_amber)
                    .child(sig.label[s..e].to_string()),
            )
            .when(e < sig.label.len(), |el| {
                el.child(
                    div()
                        .text_color(pal.text_primary)
                        .child(sig.label[e..].to_string()),
                )
            })
            .into_any_element()
    } else {
        div()
            .font_family(mono.clone())
            .text_size(px(11.5))
            .text_color(pal.text_primary)
            .child(sig.label.clone())
            .into_any_element()
    };

    let doc_snippet = active_param
        .and_then(|p| p.documentation.as_deref())
        .filter(|d| !d.trim().is_empty())
        .or_else(|| sig.documentation.as_deref().filter(|d| !d.trim().is_empty()))
        .map(|d| d.trim().chars().take(220).collect::<String>());

    let m_close = model.clone();

    Some(
        div()
            .id("yare_lsp_signature_help")
            .absolute()
            .left(px(left))
            .top(px(top))
            .max_w(px(520.0))
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(5.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_md()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .when(help.signatures.len() > 1, |el| {
                                el.child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(px(10.0))
                                        .text_color(pal.accent_blue)
                                        .child(format!(
                                            "{}/{}",
                                            help.active_signature + 1,
                                            help.signatures.len()
                                        )),
                                )
                            })
                            .child(sig_line),
                    )
                    .child(
                        div()
                            .id("lsp_sig_close")
                            .px(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(pal.text_muted)
                            .hover(move |s| s.text_color(pal.text_bright))
                            .child("×")
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                m_close.update(cx, |st, cx| {
                                    st.wb.signature_help.open = false;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .when_some(doc_snippet, |el, doc| {
                el.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(pal.text_secondary)
                        .child(doc),
                )
            })
            .into_any_element(),
    )
}

fn render_code_action_popup(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let active_idx = st.wb.active_tab?;
    let tab = st.wb.tabs.get(active_idx)?;
    if !st.wb.code_action.open
        || st.wb.code_action.tab_path != tab.path
        || st.wb.code_action.actions.is_empty()
    {
        return None;
    }
    let bounds = st.last_editor_bounds?;
    let (cx_rel, cy_rel, ch) = tab.editor.cursor_rect();
    let b_min_x = f32::from(bounds.origin.x - st.frame_inset.x);
    let b_min_y = f32::from(bounds.origin.y - st.frame_inset.y);
    let b_max_x = b_min_x + f32::from(bounds.size.width);

    let left = (b_min_x + cx_rel).clamp(b_min_x + 8.0, (b_max_x - 360.0).max(b_min_x + 8.0));
    let top = b_min_y + cy_rel + ch.max(18.0) + 4.0;
    let selected = st
        .wb
        .code_action
        .selected
        .min(st.wb.code_action.actions.len() - 1);
    let mono = st.font_family.clone();

    let rows: Vec<AnyElement> = st
        .wb
        .code_action
        .actions
        .iter()
        .enumerate()
        .map(|(idx, act)| {
            let is_sel = idx == selected;
            let badge = if act.is_preferred { "★" } else { "⚡" };
            let badge_col = if act.is_preferred {
                pal.accent_amber
            } else {
                pal.accent_blue
            };
            let short_kind = act
                .kind
                .as_deref()
                .map(|k| k.split('.').next().unwrap_or(k).to_string());
            let act_clone = act.clone();
            let m = model.clone();

            div()
                .id(("lsp_ca_row", idx))
                .w_full()
                .h(px(23.0))
                .px(px(8.0))
                .rounded(px(3.0))
                .bg(if is_sel {
                    pal.bg_list_active
                } else {
                    Hsla::transparent_black()
                })
                .hover(move |s| {
                    if is_sel {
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
                .child(div().text_size(px(11.0)).text_color(badge_col).child(badge))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(11.5))
                        .text_color(if is_sel {
                            pal.text_bright
                        } else {
                            pal.text_primary
                        })
                        .child(act.title.clone()),
                )
                .when_some(short_kind, |el, sk| {
                    el.child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(10.0))
                            .text_color(pal.text_muted)
                            .child(sk),
                    )
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    m.update(cx, |st, cx| {
                        st.wb.code_action.open = false;
                        st.wb.execute_code_action(active_idx, act_clone.clone());
                        st.wb.pending_editor_focus = true;
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    Some(
        div()
            .id("yare_lsp_code_actions")
            .absolute()
            .left(px(left))
            .top(px(top))
            .min_w(px(280.0))
            .max_w(px(460.0))
            .p(px(6.0))
            .rounded(px(5.0))
            .bg(pal.bg_elevated)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_md()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(px(4.0))
                    .pb(px(3.0))
                    .border_b_1()
                    .border_color(pal.border_subtle)
                    .text_size(px(10.0))
                    .text_color(pal.text_muted)
                    .child("Code Actions / Quick Fix  (Enter to apply, Esc to close)"),
            )
            .child(
                div()
                    .id("yare_lsp_ca_scroll")
                    .max_h(px(220.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .children(rows),
            )
            .into_any_element(),
    )
}

fn render_rename_modal(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    if !st.wb.rename_modal.open {
        return None;
    }
    let valid = !st.wb.rename_modal.new_name.trim().is_empty();
    let m_ok = model.clone();
    let m_cancel = model.clone();
    let m_bg = model.clone();

    Some(
        div()
            .id("yare_rename_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.4))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_bg.update(cx, |st, cx| {
                    st.wb.rename_modal.open = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(380.0))
                    .p(px(16.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text_bright)
                            .child("Rename Symbol (F2)"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(pal.text_secondary)
                            .child("Enter the new symbol name across the workspace:"),
                    )
                    .child(Input::new(&inputs.rename_symbol).small())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("rename_cancel")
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
                                            st.wb.rename_modal.open = false;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .id("rename_submit")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(if valid {
                                        pal.accent_blue
                                    } else {
                                        pal.bg_chrome
                                    })
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(if valid {
                                        pal.text_on_accent
                                    } else {
                                        pal.text_muted
                                    })
                                    .child("Rename")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        if valid {
                                            m_ok.update(cx, |st, cx| {
                                                let name =
                                                    st.wb.rename_modal.new_name.trim().to_string();
                                                if !name.is_empty() {
                                                    st.wb.rename_modal.open = false;
                                                    st.wb.submit_lsp_rename(name);
                                                }
                                                cx.notify();
                                            });
                                        }
                                    }),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

fn render_symbol_outline_modal(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    let active_idx = st.wb.active_tab?;
    let tab = st.wb.tabs.get(active_idx)?;
    if !st.wb.symbol_outline.open || st.wb.symbol_outline.tab_path != tab.path {
        return None;
    }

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
    let selected = if filtered.is_empty() {
        0
    } else {
        st.wb.symbol_outline.selected.min(filtered.len() - 1)
    };
    let mono = st.font_family.clone();

    let rows: Vec<AnyElement> = filtered
        .iter()
        .enumerate()
        .map(|(pos_idx, &sym_idx)| {
            let sym = &st.wb.symbol_outline.symbols[sym_idx];
            let is_sel = pos_idx == selected;
            let indent = (sym.depth.min(5) as f32) * 12.0;
            let display = if let Some(c) = &sym.container_name {
                format!("{}  ·  {c}", sym.name)
            } else {
                sym.name.clone()
            };
            let line = sym.selection_range.start.line as usize;
            let col = sym.selection_range.start.character as usize;
            let m = model.clone();

            div()
                .id(("sym_outline_row", pos_idx))
                .w_full()
                .h(px(23.0))
                .pl(px(8.0 + indent))
                .pr(px(8.0))
                .rounded(px(3.0))
                .bg(if is_sel {
                    pal.bg_list_active
                } else {
                    Hsla::transparent_black()
                })
                .hover(move |s| {
                    if is_sel {
                        s
                    } else {
                        s.bg(pal.bg_hover)
                    }
                })
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(30.0))
                        .flex_none()
                        .font_family(mono.clone())
                        .text_size(px(10.0))
                        .text_color(symbol_kind_color(sym.kind, pal))
                        .child(sym.kind_badge()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .font_family(mono.clone())
                        .text_size(px(11.5))
                        .text_color(if is_sel {
                            pal.text_bright
                        } else {
                            pal.text_primary
                        })
                        .child(display),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(10.5))
                        .text_color(pal.text_muted)
                        .child(format!("Ln {}", line + 1)),
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    m.update(cx, |st, cx| {
                        st.wb.symbol_outline.open = false;
                        st.wb.goto_symbol_in_active_tab(line, col);
                        st.wb.pending_editor_focus = true;
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    let m_bg = model.clone();
    let m_close = model.clone();

    Some(
        div()
            .id("yare_symbol_outline_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.3))
            .flex()
            .justify_center()
            .pt(px(56.0))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_bg.update(cx, |st, cx| {
                    st.wb.symbol_outline.open = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(520.0))
                    .max_h(px(400.0))
                    .p(px(12.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.text_bright)
                                    .child("Go to Symbol in File (Ctrl+Shift+O)"),
                            )
                            .child(
                                div()
                                    .id("sym_outline_close")
                                    .px(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(13.0))
                                    .text_color(pal.text_secondary)
                                    .child("×")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_close.update(cx, |st, cx| {
                                            st.wb.symbol_outline.open = false;
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    .child(Input::new(&inputs.symbol_outline_query).small())
                    .child(if rows.is_empty() {
                        div()
                            .py(px(12.0))
                            .text_size(px(12.0))
                            .text_color(pal.text_muted)
                            .child("No matching symbols.")
                            .into_any_element()
                    } else {
                        div()
                            .id("yare_sym_outline_scroll")
                            .max_h(px(300.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .children(rows)
                            .into_any_element()
                    }),
            )
            .into_any_element(),
    )
}

fn render_workspace_symbol_modal(
    model: &Entity<WorkbenchModel>,
    inputs: &InputRegistry,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    if !st.wb.workspace_symbol.open {
        return None;
    }
    let is_remote = st.wb.workspace_symbol.scope == Some(LspScope::Remote);
    let selected = if st.wb.workspace_symbol.results.is_empty() {
        0
    } else {
        st.wb
            .workspace_symbol
            .selected
            .min(st.wb.workspace_symbol.results.len() - 1)
    };
    let mono = st.font_family.clone();

    let rows: Vec<AnyElement> = st
        .wb
        .workspace_symbol
        .results
        .iter()
        .enumerate()
        .map(|(idx, sym)| {
            let is_sel = idx == selected;
            let display = if let Some(c) = &sym.container_name {
                format!("{}  ·  {c}", sym.name)
            } else {
                sym.name.clone()
            };
            let path = uri_to_path(&sym.location.uri, is_remote);
            let file = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
            let line = sym.location.range.start.line as usize;
            let col = sym.location.range.start.character as usize;
            let path_jump = path.clone();
            let m = model.clone();

            div()
                .id(("ws_sym_row", idx))
                .w_full()
                .h(px(23.0))
                .px(px(8.0))
                .rounded(px(3.0))
                .bg(if is_sel {
                    pal.bg_list_active
                } else {
                    Hsla::transparent_black()
                })
                .hover(move |s| {
                    if is_sel {
                        s
                    } else {
                        s.bg(pal.bg_hover)
                    }
                })
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(30.0))
                        .flex_none()
                        .font_family(mono.clone())
                        .text_size(px(10.0))
                        .text_color(symbol_kind_color(sym.kind, pal))
                        .child(sym.kind_badge()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .font_family(mono.clone())
                        .text_size(px(11.5))
                        .text_color(if is_sel {
                            pal.text_bright
                        } else {
                            pal.text_primary
                        })
                        .child(display),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(10.5))
                        .text_color(pal.text_muted)
                        .child(format!("{file}:{}", line + 1)),
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    m.update(cx, |st, cx| {
                        st.wb.workspace_symbol.open = false;
                        st.wb.extension_detail = None;
                        st.wb
                            .jump_to_location(path_jump.clone(), is_remote, line, col);
                        st.wb.pending_editor_focus = true;
                        cx.notify();
                    });
                })
                .into_any_element()
        })
        .collect();

    let empty_msg = if st.wb.workspace_symbol.query.trim().is_empty() {
        "Type a symbol name to query workspace LSP servers..."
    } else {
        "No matching workspace symbols."
    };

    let m_bg = model.clone();
    let m_close = model.clone();

    Some(
        div()
            .id("yare_ws_symbol_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.3))
            .flex()
            .justify_center()
            .pt(px(56.0))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_bg.update(cx, |st, cx| {
                    st.wb.workspace_symbol.open = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(560.0))
                    .max_h(px(420.0))
                    .p(px(12.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.text_bright)
                                    .child("Go to Symbol in Workspace (Ctrl+T)"),
                            )
                            .child(
                                div()
                                    .id("ws_sym_close")
                                    .px(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(13.0))
                                    .text_color(pal.text_secondary)
                                    .child("×")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_close.update(cx, |st, cx| {
                                            st.wb.workspace_symbol.open = false;
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    .child(Input::new(&inputs.workspace_symbol_query).small())
                    .child(if rows.is_empty() {
                        div()
                            .py(px(12.0))
                            .text_size(px(12.0))
                            .text_color(pal.text_muted)
                            .child(empty_msg)
                            .into_any_element()
                    } else {
                        div()
                            .id("yare_ws_sym_scroll")
                            .max_h(px(320.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .children(rows)
                            .into_any_element()
                    }),
            )
            .into_any_element(),
    )
}

fn render_call_hierarchy_modal(
    model: &Entity<WorkbenchModel>,
    pal: GpuiPalette,
    cx: &App,
) -> Option<AnyElement> {
    let st = model.read(cx);
    if !st.wb.call_hierarchy.open {
        return None;
    }
    let root = st.wb.call_hierarchy.root.clone()?;
    let scope = st.wb.call_hierarchy.scope?;
    let is_remote = scope == LspScope::Remote;
    let direction = st.wb.call_hierarchy.direction;
    let loading = st.wb.call_hierarchy.loading;
    let selected = if st.wb.call_hierarchy.calls.is_empty() {
        0
    } else {
        st.wb
            .call_hierarchy
            .selected
            .min(st.wb.call_hierarchy.calls.len() - 1)
    };
    let mono = st.font_family.clone();

    let rows: Vec<AnyElement> = st
        .wb
        .call_hierarchy
        .calls
        .iter()
        .enumerate()
        .map(|(idx, call)| {
            let is_sel = idx == selected;
            let target_range = call
                .from_ranges
                .first()
                .copied()
                .unwrap_or(call.item.selection_range);
            let path = uri_to_path(&call.item.uri, is_remote);
            let file = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
            let label = if let Some(d) = &call.item.detail {
                format!("{}  ·  {d}", call.item.name)
            } else {
                call.item.name.clone()
            };
            let suffix = if call.from_ranges.len() > 1 {
                format!(" ({}x)", call.from_ranges.len())
            } else {
                String::new()
            };
            let line = target_range.start.line as usize;
            let col = target_range.start.character as usize;
            let m_jump = model.clone();
            let m_drill = model.clone();
            let item_drill = call.item.clone();

            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id(("ch_row", idx))
                        .flex_1()
                        .min_w_0()
                        .h(px(23.0))
                        .px(px(8.0))
                        .rounded(px(3.0))
                        .bg(if is_sel {
                            pal.bg_list_active
                        } else {
                            Hsla::transparent_black()
                        })
                        .hover(move |s| {
                            if is_sel {
                                s
                            } else {
                                s.bg(pal.bg_hover)
                            }
                        })
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(30.0))
                                .flex_none()
                                .font_family(mono.clone())
                                .text_size(px(10.0))
                                .text_color(symbol_kind_color(call.item.kind, pal))
                                .child(call.item.kind_badge()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .font_family(mono.clone())
                                .text_size(px(11.5))
                                .text_color(if is_sel {
                                    pal.text_bright
                                } else {
                                    pal.text_primary
                                })
                                .child(label),
                        )
                        .child(
                            div()
                                .font_family(mono.clone())
                                .text_size(px(10.5))
                                .text_color(pal.text_muted)
                                .child(format!("{file}:{}{suffix}", line + 1)),
                        )
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            m_jump.update(cx, |st, cx| {
                                st.wb.call_hierarchy.open = false;
                                st.wb.extension_detail = None;
                                st.wb.jump_to_location(path.clone(), is_remote, line, col);
                                st.wb.pending_editor_focus = true;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .id(("ch_drill", idx))
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(3.0))
                        .bg(pal.bg_chrome)
                        .border_1()
                        .border_color(pal.border_subtle)
                        .hover(move |s| s.bg(pal.bg_hover))
                        .cursor_pointer()
                        .text_size(px(10.5))
                        .text_color(pal.text_secondary)
                        .child("Drill")
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            m_drill.update(cx, |st, cx| {
                                let dir = st.wb.call_hierarchy.direction;
                                st.wb
                                    .query_call_hierarchy_calls(scope, item_drill.clone(), dir);
                                cx.notify();
                            });
                        }),
                )
                .into_any_element()
        })
        .collect();

    let m_bg = model.clone();
    let m_close = model.clone();
    let m_inc = model.clone();
    let m_out = model.clone();
    let m_root = model.clone();
    let root_for_inc = root.clone();
    let root_for_out = root.clone();
    let root_for_jump = root.clone();

    Some(
        div()
            .id("yare_call_hierarchy_backdrop")
            .absolute()
            .inset_0()
            .bg(Hsla::black().opacity(0.3))
            .flex()
            .justify_center()
            .pt(px(56.0))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                m_bg.update(cx, |st, cx| {
                    st.wb.call_hierarchy.open = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(600.0))
                    .max_h(px(440.0))
                    .p(px(14.0))
                    .rounded(px(6.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.text_bright)
                                    .child("Call Hierarchy (Alt+Shift+H)"),
                            )
                            .child(
                                div()
                                    .id("ch_close")
                                    .px(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(13.0))
                                    .text_color(pal.text_secondary)
                                    .child("×")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_close.update(cx, |st, cx| {
                                            st.wb.call_hierarchy.open = false;
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    // Root symbol header
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(px(10.5))
                                    .text_color(symbol_kind_color(root.kind, pal))
                                    .child(root.kind_badge()),
                            )
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(pal.text_bright)
                                    .child(root.name.clone()),
                            )
                            .when_some(root.detail.clone(), |el, d| {
                                el.child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(px(10.5))
                                        .text_color(pal.text_muted)
                                        .child(d),
                                )
                            }),
                    )
                    // Direction tabs + Go to Root
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .pb(px(6.0))
                            .border_b_1()
                            .border_color(pal.border_subtle)
                            .child(
                                div()
                                    .id("ch_dir_in")
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .bg(if direction == CallHierarchyDirection::Incoming {
                                        pal.bg_list_active
                                    } else {
                                        pal.bg_chrome
                                    })
                                    .text_size(px(11.5))
                                    .text_color(pal.text_primary)
                                    .child("Incoming Calls (Callers)")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_inc.update(cx, |st, cx| {
                                            st.wb.query_call_hierarchy_calls(
                                                scope,
                                                root_for_inc.clone(),
                                                CallHierarchyDirection::Incoming,
                                            );
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .id("ch_dir_out")
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .bg(if direction == CallHierarchyDirection::Outgoing {
                                        pal.bg_list_active
                                    } else {
                                        pal.bg_chrome
                                    })
                                    .text_size(px(11.5))
                                    .text_color(pal.text_primary)
                                    .child("Outgoing Calls (Callees)")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_out.update(cx, |st, cx| {
                                            st.wb.query_call_hierarchy_calls(
                                                scope,
                                                root_for_out.clone(),
                                                CallHierarchyDirection::Outgoing,
                                            );
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .id("ch_goto_root")
                                    .ml_auto()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(3.0))
                                    .bg(pal.bg_chrome)
                                    .border_1()
                                    .border_color(pal.border_strong)
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .text_color(pal.accent_blue)
                                    .child("Go to Root")
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        m_root.update(cx, |st, cx| {
                                            st.wb.call_hierarchy.open = false;
                                            let path = uri_to_path(&root_for_jump.uri, is_remote);
                                            let r = root_for_jump.selection_range;
                                            st.wb.jump_to_location(
                                                path,
                                                is_remote,
                                                r.start.line as usize,
                                                r.start.character as usize,
                                            );
                                            st.wb.pending_editor_focus = true;
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    // Results list
                    .child(if loading {
                        div()
                            .py(px(12.0))
                            .text_size(px(12.0))
                            .text_color(pal.text_muted)
                            .child("Loading call hierarchy from LSP...")
                            .into_any_element()
                    } else if rows.is_empty() {
                        div()
                            .py(px(12.0))
                            .text_size(px(12.0))
                            .text_color(pal.text_muted)
                            .child(match direction {
                                CallHierarchyDirection::Incoming => "No incoming callers found.",
                                CallHierarchyDirection::Outgoing => "No outgoing callees found.",
                            })
                            .into_any_element()
                    } else {
                        div()
                            .id("yare_ch_scroll")
                            .max_h(px(300.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .children(rows)
                            .into_any_element()
                    }),
            )
            .into_any_element(),
    )
}

fn utf16_to_byte(s: &str, u16_off: usize) -> usize {
    let mut acc = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        if acc >= u16_off {
            return byte_idx;
        }
        acc += ch.len_utf16();
    }
    s.len()
}

fn completion_kind_color(kind: u32, pal: GpuiPalette) -> Hsla {
    match kind {
        2..=4 => rgba_to_hsla(Rgba::from_rgb(0xDC, 0xDC, 0xAA)),
        5 | 6 | 10 => rgba_to_hsla(Rgba::from_rgb(0x9C, 0xDC, 0xFE)),
        7 | 8 | 22 | 25 => rgba_to_hsla(Rgba::from_rgb(0x4E, 0xC9, 0xB0)),
        14 => rgba_to_hsla(Rgba::from_rgb(0x56, 0x9C, 0xD6)),
        15 => rgba_to_hsla(Rgba::from_rgb(0xC5, 0x86, 0xC0)),
        _ => pal.text_secondary,
    }
}

fn symbol_kind_color(kind: u32, pal: GpuiPalette) -> Hsla {
    match kind {
        5 | 10 | 11 | 23 | 26 => pal.accent_amber,
        6 | 9 | 12 => pal.accent_blue,
        2..=4 => pal.accent_green,
        _ => pal.text_secondary,
    }
}
