use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, BorderStyle, Bounds, ClipboardItem, ContentMask, Context, Corners, CursorStyle, Edges,
    Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, KeyDownEvent, LayoutId,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels,
    Point, ScrollDelta, ScrollEvent, ShapedLine, SharedString, StrikethroughStyle, Style,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, fill, font, point, px, quad,
    relative, size,
};
use sweeteditor::{
    CurrentLineRenderMode, EditorActionResult, EditorRenderModel, FoldState, GestureEvent,
    GestureEventType, HIT_TARGET_CODELENS, HIT_TARGET_LINK, KeyCode, MODIFIER_ALT, MODIFIER_CTRL,
    MODIFIER_META, MODIFIER_NONE, MODIFIER_SHIFT, PointerCursorType, RangeEffectUnderlineStyle,
    ScrollbarModel, TextMeasurer, VisualLineKind, VisualRun, VisualRunType,
};
use yare_lsp::LspCompletionItem;
use yare_workbench::state::{
    DialogKind, EditorTab, extract_identifier_prefix, utf16_col_to_byte_idx,
};

use crate::measurer::{GpuiTextMeasurer, font_for_sweeteditor_style};
use crate::model::WorkbenchModel;
use crate::theme::{GpuiPalette, argb_to_hsla};

/// Bridges focus, mouse, scroll, keyboard shortcuts, LSP triggers, and native platform IME
/// (`EntityInputHandler`) to the active [`SweetEditor`](sweeteditor::Editor) tab inside
/// [`WorkbenchModel`].
pub struct EditorInputTarget {
    pub model: Entity<WorkbenchModel>,
    pub focus_handle: FocusHandle,
}

impl EditorInputTarget {
    pub fn new(model: Entity<WorkbenchModel>, focus_handle: FocusHandle) -> Self {
        Self {
            model,
            focus_handle,
        }
    }

    pub fn apply_action_result(tab: &mut EditorTab, res: &EditorActionResult) -> bool {
        let mut rebuild = res.needs_redraw
            || res.cursor_changed
            || res.selection_changed
            || res.scroll_changed
            || res.decoration_changed;
        if res.cursor_changed || !res.text_changes.is_empty() {
            tab.cursor_blink_epoch = Instant::now();
        }
        if !res.text_changes.is_empty() {
            tab.dirty = true;
            tab.needs_highlight = true;
            tab.last_edit_at = Some(Instant::now());
            tab.lsp_dirty_sync = true;
            tab.last_lsp_edit_at = Some(Instant::now());
            tab.pending_text_changes
                .extend(res.text_changes.iter().cloned());
            tab.pending_lsp_changes
                .extend(res.text_changes.iter().cloned());
            rebuild = true;
        }
        if rebuild {
            tab.render_model = None;
        }
        rebuild
    }

    pub fn ensure_cursor_comfort(tab: &mut EditorTab, measurer: &mut GpuiTextMeasurer) {
        let Ok(scroll) = tab.editor.scroll_metrics() else {
            return;
        };
        let vp_h = scroll.viewport_size.height;
        let vp_w = scroll.viewport_size.width;
        if vp_h <= 1.0 || vp_w <= 1.0 {
            return;
        }
        let metrics = measurer.font_metrics();
        let (cx, cy, ch) = tab.editor.cursor_rect();
        let eff_line_h = ch.max(metrics.line_height()).max(16.0);

        let max_top = ((vp_h - eff_line_h) * 0.25).max(0.0);
        let top_margin = (eff_line_h * 2.0).min(max_top);

        let sb_clearance = if scroll.can_scroll_x { 14.0 } else { 6.0 };
        let max_bottom = ((vp_h - eff_line_h - top_margin) * 0.45).max(0.0);
        let bottom_margin = (eff_line_h * 3.0 + sb_clearance).min(max_bottom);

        let mut target_y = scroll.scroll_y;
        if cy < top_margin && scroll.scroll_y > 0.0 {
            target_y = (scroll.scroll_y - (top_margin - cy)).max(0.0);
        } else if cy + eff_line_h > vp_h - bottom_margin && scroll.scroll_y < scroll.max_scroll_y {
            let overshoot = (cy + eff_line_h) - (vp_h - bottom_margin);
            target_y = (scroll.scroll_y + overshoot).min(scroll.max_scroll_y);
        }

        let mut target_x = scroll.scroll_x;
        let right_margin = if scroll.can_scroll_y { 36.0 } else { 24.0 };
        if scroll.can_scroll_x
            && cx > vp_w - right_margin
            && scroll.scroll_x < scroll.max_scroll_x
        {
            let overshoot = cx - (vp_w - right_margin);
            target_x = (scroll.scroll_x + overshoot + 24.0).min(scroll.max_scroll_x);
        }

        if (target_x - scroll.scroll_x).abs() > 0.5 || (target_y - scroll.scroll_y).abs() > 0.5 {
            let _ = tab.editor.set_scroll(target_x, target_y, measurer);
            tab.render_model = None;
        }
    }

    pub fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let gt = match event.button {
            MouseButton::Left => GestureEventType::MouseDown,
            MouseButton::Right => GestureEventType::MouseRightDown,
            _ => return,
        };
        self.model.update(cx, |m, cx| {
            m.close_transient_menus();
            m.last_editor_pointer = Some(event.position);
            let Some(bounds) = m.last_editor_bounds else {
                return;
            };
            let lx = f32::from(event.position.x - bounds.origin.x);
            let ly = f32::from(event.position.y - bounds.origin.y);
            let mut measurer = m.measurer(cx);
            let Some(active_idx) = m.wb.active_tab else {
                return;
            };
            if active_idx >= m.wb.tabs.len() {
                return;
            }
            if gt == GestureEventType::MouseDown {
                m.wb.completion.open = false;
                m.wb.hover.open = false;
                m.wb.hover.popup_rect = None;
                m.wb.code_action.open = false;
            }
            let mut codelens_cmd: Option<i32> = None;
            let mut link_target: Option<String> = None;
            {
                let tab = &mut m.wb.tabs[active_idx];
                if gt == GestureEventType::MouseDown {
                    tab.mouse_primary_down = true;
                }
                let ge = GestureEvent::mouse(gt, lx, ly, map_modifiers(event.modifiers));
                if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                    Self::apply_action_result(tab, &res);
                    if res.hit_target.target_type == HIT_TARGET_CODELENS
                        && res.hit_target.icon_id > 0
                    {
                        codelens_cmd = Some(res.hit_target.icon_id);
                    } else if res.hit_target.target_type == HIT_TARGET_LINK {
                        link_target = tab.editor.link_target_at(
                            res.hit_target.line.max(0) as usize,
                            res.hit_target.column.max(0) as usize,
                        );
                    }
                }
            }
            if let Some(cmd_id) = codelens_cmd {
                m.wb.handle_codelens_click(active_idx, cmd_id);
            } else if let Some(target) = link_target {
                m.wb.open_document_link_target(active_idx, target);
            }
            m.wb.poll_document_highlights(active_idx);
            cx.notify();
        });
        window.notify_text_selection_changed(&self.focus_handle);
    }

    pub fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut selection_changed = false;
        self.model.update(cx, |m, cx| {
            m.last_editor_pointer = Some(event.position);
            let Some(bounds) = m.last_editor_bounds else {
                return;
            };
            let inside = bounds.contains(&event.position);
            let Some(active_idx) = m.wb.active_tab else {
                return;
            };
            if active_idx >= m.wb.tabs.len() {
                return;
            }
            let dragging = m.wb.tabs[active_idx].mouse_primary_down || event.dragging();
            if !dragging && !inside {
                // Pointer left editor canvas — dismiss mouse-triggered hover unless hovering popup
                if m.wb.hover.open && m.wb.hover.from_mouse {
                    let in_popup = m.wb.hover.popup_rect.is_some_and(|r| {
                        let px_f = f32::from(event.position.x);
                        let py_f = f32::from(event.position.y);
                        px_f >= r[0] - 12.0
                            && px_f <= r[2] + 12.0
                            && py_f >= r[1] - 12.0
                            && py_f <= r[3] + 12.0
                    });
                    if !in_popup {
                        m.wb.hover.open = false;
                        m.wb.hover.queried_pos = None;
                        m.wb.hover.popup_rect = None;
                        cx.notify();
                    }
                }
                return;
            }
            let lx = f32::from(event.position.x - bounds.origin.x);
            let ly = f32::from(event.position.y - bounds.origin.y);
            let mut measurer = m.measurer(cx);
            let mut changed = false;
            {
                let tab = &mut m.wb.tabs[active_idx];
                let ge = GestureEvent::mouse(
                    GestureEventType::MouseMove,
                    lx,
                    ly,
                    map_modifiers(event.modifiers),
                );
                if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                    changed = Self::apply_action_result(tab, &res);
                }
            }
            // Track pointer dwell for automatic LSP hover & diagnostics
            if !dragging && inside && !m.wb.completion.open {
                let pos_f = [f32::from(event.position.x), f32::from(event.position.y)];
                let moved = m.wb.hover.pointer_pos.is_none_or(|prev| {
                    let dx = prev[0] - pos_f[0];
                    let dy = prev[1] - pos_f[1];
                    (dx * dx + dy * dy).sqrt() > 4.0
                });
                if moved {
                    m.wb.hover.pointer_pos = Some(pos_f);
                    m.wb.hover.pointer_still_since = Some(Instant::now());
                    if m.wb.hover.open && m.wb.hover.from_mouse {
                        let in_popup = m.wb.hover.popup_rect.is_some_and(|r| {
                            pos_f[0] >= r[0] - 12.0
                                && pos_f[0] <= r[2] + 12.0
                                && pos_f[1] >= r[1] - 12.0
                                && pos_f[1] <= r[3] + 12.0
                        });
                        if !in_popup {
                            let still_same = m.wb.tabs[active_idx]
                                .render_model
                                .as_ref()
                                .and_then(|model| {
                                    let metrics = measurer.font_metrics();
                                    hit_test_render_model(
                                        model,
                                        bounds.origin,
                                        event.position,
                                        metrics.line_height(),
                                        metrics.ascent,
                                        &measurer,
                                        &m.font_family,
                                        m.wb.config.editor.font_size,
                                    )
                                })
                                .is_some_and(|(hl, hc)| {
                                    hl == m.wb.hover.line
                                        && (hc as isize - m.wb.hover.col as isize).abs() <= 6
                                });
                            if !still_same {
                                m.wb.hover.open = false;
                                m.wb.hover.queried_pos = None;
                                m.wb.hover.popup_rect = None;
                                changed = true;
                            }
                        }
                    }
                }
            }
            if changed {
                selection_changed = true;
                cx.notify();
            }
        });
        if selection_changed {
            window.notify_text_selection_changed(&self.focus_handle);
        }
    }

    pub fn handle_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        let mut released = false;
        self.model.update(cx, |m, cx| {
            let Some(bounds) = m.last_editor_bounds else {
                return;
            };
            let Some(active_idx) = m.wb.active_tab else {
                return;
            };
            if active_idx >= m.wb.tabs.len() || !m.wb.tabs[active_idx].mouse_primary_down {
                return;
            }
            released = true;
            let lx = f32::from(event.position.x - bounds.origin.x);
            let ly = f32::from(event.position.y - bounds.origin.y);
            let mut measurer = m.measurer(cx);
            let mut codelens_cmd: Option<i32> = None;
            let mut link_target: Option<String> = None;
            let inside = bounds.contains(&event.position);
            {
                let tab = &mut m.wb.tabs[active_idx];
                tab.mouse_primary_down = false;
                let ge = GestureEvent::mouse(
                    GestureEventType::MouseUp,
                    lx,
                    ly,
                    map_modifiers(event.modifiers),
                );
                if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                    Self::apply_action_result(tab, &res);
                    if res.hit_target.target_type == HIT_TARGET_CODELENS
                        && res.hit_target.icon_id > 0
                    {
                        codelens_cmd = Some(res.hit_target.icon_id);
                    } else if res.hit_target.target_type == HIT_TARGET_LINK {
                        link_target = tab.editor.link_target_at(
                            res.hit_target.line.max(0) as usize,
                            res.hit_target.column.max(0) as usize,
                        );
                    }
                }
            }
            if let Some(cmd_id) = codelens_cmd {
                m.wb.handle_codelens_click(active_idx, cmd_id);
            } else if let Some(target) = link_target {
                m.wb.open_document_link_target(active_idx, target);
            } else if inside && (event.modifiers.control || event.modifiers.platform) {
                let pos = m.wb.tabs[active_idx].editor.cursor_position();
                let line_u = pos.line.max(0) as usize;
                let col_u = pos.column.max(0) as usize;
                if let Some(target) = m.wb.tabs[active_idx].editor.link_target_at(line_u, col_u) {
                    m.wb.open_document_link_target(active_idx, target);
                } else {
                    m.wb.request_lsp_definition(active_idx, line_u, col_u);
                }
            }
            m.wb.poll_document_highlights(active_idx);
            cx.notify();
        });
        if released {
            window.notify_text_selection_changed(&self.focus_handle);
        }
    }

    pub fn handle_scroll(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.model.update(cx, |m, cx| {
            let Some(bounds) = m.last_editor_bounds else {
                return;
            };
            let lx = f32::from(event.position.x - bounds.origin.x);
            let ly = f32::from(event.position.y - bounds.origin.y);
            let mut measurer = m.measurer(cx);
            let line_h = measurer.font_metrics().line_height();
            let px_delta = match event.delta {
                ScrollDelta::Pixels(p) => p,
                ScrollDelta::Lines(l) => point(
                    px(l.x * (line_h * 2.0).max(40.0)),
                    px(l.y * (line_h * 2.0).max(40.0)),
                ),
            };
            if event.modifiers.control || event.modifiers.platform {
                let dy = f32::from(px_delta.y);
                if dy.abs() > f32::EPSILON {
                    let delta = if dy > 0.0 { 1.0 } else { -1.0 };
                    m.wb.adjust_font_size(delta);
                    cx.notify();
                }
                return;
            }
            let Some(active_idx) = m.wb.active_tab else {
                return;
            };
            if let Some(tab) = m.wb.tabs.get_mut(active_idx) {
                let ge = GestureEvent::wheel(
                    lx,
                    ly,
                    f32::from(px_delta.x),
                    f32::from(px_delta.y),
                    map_modifiers(event.modifiers),
                );
                if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                    Self::apply_action_result(tab, &res);
                }
                m.wb.poll_viewport_lsp_enhancements(active_idx);
                m.wb.refresh_sweetline_for_tab(active_idx);
                cx.notify();
            }
        });
    }

    pub fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let mods = ks.modifiers;
        let primary = mods.control || mods.platform;
        let key = ks.key.as_str();

        let mut text_changed = false;
        let mut sel_changed = false;

        self.model.update(cx, |m, cx| {
            let Some(active_idx) = m.wb.active_tab else {
                return;
            };
            if active_idx >= m.wb.tabs.len() {
                return;
            }

            // 1. Intercept navigation keys when Code Actions popup is open
            if m.wb.code_action.open
                && m.wb.code_action.tab_path == m.wb.tabs[active_idx].path
                && !primary
                && !mods.alt
            {
                let count = m.wb.code_action.actions.len();
                match key {
                    "escape" => {
                        m.wb.code_action.open = false;
                        cx.notify();
                        return;
                    }
                    "down" if count > 0 => {
                        m.wb.code_action.selected = (m.wb.code_action.selected + 1) % count;
                        cx.notify();
                        return;
                    }
                    "up" if count > 0 => {
                        m.wb.code_action.selected = if m.wb.code_action.selected == 0 {
                            count - 1
                        } else {
                            m.wb.code_action.selected - 1
                        };
                        cx.notify();
                        return;
                    }
                    "enter" if count > 0 => {
                        let chosen = m.wb.code_action.actions
                            [m.wb.code_action.selected.min(count - 1)]
                        .clone();
                        m.wb.code_action.open = false;
                        m.wb.execute_code_action(active_idx, chosen);
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            }

            // 2. Intercept navigation/accept keys when LSP Completion popup is open
            if m.wb.completion.open
                && m.wb.completion.tab_path == m.wb.tabs[active_idx].path
                && !primary
                && !mods.alt
            {
                let prefix = extract_identifier_prefix(&m.wb.tabs[active_idx]);
                let visible = filter_completion_indices(&m.wb.completion.items, &prefix);
                match key {
                    "down" if !visible.is_empty() => {
                        m.wb.completion.selected = (m.wb.completion.selected + 1) % visible.len();
                        cx.notify();
                        return;
                    }
                    "up" if !visible.is_empty() => {
                        m.wb.completion.selected = if m.wb.completion.selected == 0 {
                            visible.len() - 1
                        } else {
                            m.wb.completion.selected - 1
                        };
                        cx.notify();
                        return;
                    }
                    "enter" | "tab" if !visible.is_empty() => {
                        let idx = visible[m.wb.completion.selected.min(visible.len() - 1)];
                        let item = m.wb.completion.items[idx].clone();
                        m.wb.completion.open = false;
                        m.wb.apply_completion_item(active_idx, item);
                        text_changed = true;
                        cx.notify();
                        return;
                    }
                    "escape" => {
                        m.wb.completion.open = false;
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            }

            // 3. Escape dismisses hover, signature help, or linked-editing
            if key == "escape" && !primary && !mods.alt {
                if m.wb.hover.open {
                    m.wb.hover.open = false;
                    m.wb.hover.popup_rect = None;
                    m.wb.signature_help.open = false;
                    cx.notify();
                    return;
                }
                if m.wb.signature_help.open {
                    m.wb.signature_help.open = false;
                    cx.notify();
                    return;
                }
                if m.wb.tabs[active_idx].editor.is_in_linked_editing() {
                    let mut measurer = m.measurer(cx);
                    if let Ok(res) = m.wb.tabs[active_idx]
                        .editor
                        .cancel_linked_editing(&mut measurer)
                    {
                        Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                    }
                    cx.notify();
                    return;
                }
            }

            // 4. Linked Editing snippet tabstop navigation
            if !primary
                && !mods.alt
                && key == "tab"
                && m.wb.tabs[active_idx].editor.is_in_linked_editing()
            {
                let mut measurer = m.measurer(cx);
                let nav = if mods.shift {
                    m.wb.tabs[active_idx].editor.linked_editing_prev(&mut measurer)
                } else {
                    m.wb.tabs[active_idx].editor.linked_editing_next(&mut measurer)
                };
                if let Ok(res) = nav {
                    Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                    Self::ensure_cursor_comfort(&mut m.wb.tabs[active_idx], &mut measurer);
                }
                cx.notify();
                return;
            }

            // 5. LSP 3.17 VS Code shortcuts
            let pos = m.wb.tabs[active_idx].editor.cursor_position();
            let line_u = pos.line.max(0) as usize;
            let col_u = pos.column.max(0) as usize;

            if primary && mods.shift && !mods.alt && key == "space" {
                m.wb.request_lsp_signature_help(active_idx, line_u, col_u, None, false);
                cx.notify();
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "space" {
                m.wb.completion.auto_trigger_at = None;
                m.wb.request_lsp_completion(active_idx, line_u, col_u, None, true);
                cx.notify();
                return;
            }
            if key == "f12" {
                if !primary && !mods.alt && !mods.shift {
                    m.wb.request_lsp_definition(active_idx, line_u, col_u);
                    cx.notify();
                    return;
                }
                if mods.shift && !primary && !mods.alt {
                    m.wb.request_lsp_references(active_idx, line_u, col_u);
                    cx.notify();
                    return;
                }
                if primary && !mods.alt && !mods.shift {
                    m.wb.request_lsp_implementation(active_idx, line_u, col_u);
                    cx.notify();
                    return;
                }
                if mods.alt && !primary && !mods.shift {
                    m.wb.request_lsp_type_definition(active_idx, line_u, col_u);
                    cx.notify();
                    return;
                }
            }
            if key == "f2" && !primary && !mods.alt && !mods.shift {
                m.wb.request_lsp_prepare_rename(active_idx, line_u, col_u);
                cx.notify();
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "." {
                m.wb.request_lsp_code_actions(active_idx, line_u, col_u);
                cx.notify();
                return;
            }
            if primary && mods.shift && !mods.alt && key == "o" {
                m.wb.request_lsp_document_symbols(active_idx);
                cx.notify();
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "t" {
                m.wb.open_workspace_symbols();
                cx.notify();
                return;
            }
            if primary && !mods.shift && !mods.alt && key == "k" {
                m.wb.request_lsp_hover(active_idx, line_u, col_u, false);
                cx.notify();
                return;
            }
            if mods.shift && mods.alt && !primary {
                match key {
                    "f" => {
                        m.wb.request_lsp_format(active_idx);
                        cx.notify();
                        return;
                    }
                    "right" => {
                        m.wb.expand_selection_for_tab(active_idx);
                        cx.notify();
                        return;
                    }
                    "left" => {
                        m.wb.shrink_selection_for_tab(active_idx);
                        cx.notify();
                        return;
                    }
                    "h" => {
                        m.wb.request_lsp_call_hierarchy(active_idx, line_u, col_u);
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            }

            // 6. Standard editor editing, clipboard, folding, find/replace, save shortcuts
            if primary && !mods.alt {
                match key {
                    "c" if !mods.shift => {
                        let sel = m.wb.tabs[active_idx].editor.selected_text();
                        if !sel.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(sel));
                        }
                        return;
                    }
                    "x" if !mods.shift => {
                        let sel = m.wb.tabs[active_idx].editor.selected_text();
                        if !sel.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(sel));
                            let mut measurer = m.measurer(cx);
                            if let Ok(res) = m.wb.tabs[active_idx].editor.backspace(&mut measurer) {
                                Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                                Self::ensure_cursor_comfort(&mut m.wb.tabs[active_idx], &mut measurer);
                            }
                            text_changed = true;
                            cx.notify();
                        }
                        return;
                    }
                    "v" if !mods.shift => {
                        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                            && !text.is_empty()
                        {
                            let mut measurer = m.measurer(cx);
                            m.wb.completion.open = false;
                            m.wb.hover.open = false;
                            if let Ok(res) =
                                m.wb.tabs[active_idx].editor.insert_text(&text, &mut measurer)
                            {
                                Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                                Self::ensure_cursor_comfort(&mut m.wb.tabs[active_idx], &mut measurer);
                            }
                            text_changed = true;
                            cx.notify();
                        }
                        return;
                    }
                    "a" if !mods.shift => {
                        let mut measurer = m.measurer(cx);
                        if let Ok(res) = m.wb.tabs[active_idx].editor.select_all(&mut measurer) {
                            Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                        }
                        sel_changed = true;
                        cx.notify();
                        return;
                    }
                    "z" if !mods.shift => {
                        let mut measurer = m.measurer(cx);
                        if let Ok(res) = m.wb.tabs[active_idx].editor.undo(&mut measurer) {
                            Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                            Self::ensure_cursor_comfort(&mut m.wb.tabs[active_idx], &mut measurer);
                        }
                        text_changed = true;
                        cx.notify();
                        return;
                    }
                    "y" | "z" => {
                        let mut measurer = m.measurer(cx);
                        if let Ok(res) = m.wb.tabs[active_idx].editor.redo(&mut measurer) {
                            Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                            Self::ensure_cursor_comfort(&mut m.wb.tabs[active_idx], &mut measurer);
                        }
                        text_changed = true;
                        cx.notify();
                        return;
                    }
                    "f" if !mods.shift => {
                        m.wb.find_bar.open = true;
                        m.wb.find_bar.show_replace = false;
                        m.wb.find_bar.request_focus = true;
                        cx.notify();
                        return;
                    }
                    "h" if !mods.shift => {
                        m.wb.find_bar.open = true;
                        m.wb.find_bar.show_replace = true;
                        m.wb.find_bar.request_focus = true;
                        cx.notify();
                        return;
                    }
                    "s" if !mods.shift => {
                        m.wb.request_save_tab(active_idx);
                        cx.notify();
                        return;
                    }
                    "s" if mods.shift => {
                        m.wb.spawn_file_dialog(DialogKind::SaveAs {
                            tab_index: active_idx,
                        });
                        cx.notify();
                        return;
                    }
                    "[" if mods.shift => {
                        if let Ok(res) = m.wb.tabs[active_idx].editor.fold_at(line_u) {
                            Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                            m.wb.tabs[active_idx].render_model = None;
                            m.wb.tabs[active_idx].ensure_cursor_comfort = true;
                        }
                        cx.notify();
                        return;
                    }
                    "]" if mods.shift => {
                        if let Ok(res) = m.wb.tabs[active_idx].editor.unfold_at(line_u) {
                            Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                            m.wb.tabs[active_idx].render_model = None;
                            m.wb.tabs[active_idx].ensure_cursor_comfort = true;
                        }
                        cx.notify();
                        return;
                    }
                    "=" | "+" => {
                        m.wb.adjust_font_size(1.0);
                        cx.notify();
                        return;
                    }
                    "-" => {
                        m.wb.adjust_font_size(-1.0);
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            }

            if primary && mods.alt {
                match key {
                    "[" => {
                        if let Ok(res) = m.wb.tabs[active_idx].editor.fold_all() {
                            Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                            m.wb.tabs[active_idx].render_model = None;
                        }
                        cx.notify();
                        return;
                    }
                    "]" => {
                        if let Ok(res) = m.wb.tabs[active_idx].editor.unfold_all() {
                            Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                            m.wb.tabs[active_idx].render_model = None;
                        }
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            }

            // 7. Special navigation & editing keys forwarded to SweetEditor
            if let Some(se_key) = map_special_key(key) {
                if matches!(
                    se_key,
                    KeyCode::Left
                        | KeyCode::Right
                        | KeyCode::Up
                        | KeyCode::Down
                        | KeyCode::Home
                        | KeyCode::End
                        | KeyCode::PageUp
                        | KeyCode::PageDown
                        | KeyCode::Enter
                ) {
                    m.wb.completion.open = false;
                    m.wb.completion.auto_trigger_at = None;
                    m.wb.hover.open = false;
                    m.wb.hover.popup_rect = None;
                }
                let mut measurer = m.measurer(cx);
                let mut trigger_enter_format = false;
                if let Ok(res) = m.wb.tabs[active_idx].editor.handle_key_event(
                    se_key,
                    None,
                    map_modifiers(mods),
                    &mut measurer,
                ) {
                    Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                    if res.cursor_changed || !res.text_changes.is_empty() {
                        Self::ensure_cursor_comfort(&mut m.wb.tabs[active_idx], &mut measurer);
                    }
                    if se_key == KeyCode::Enter && res.handled {
                        trigger_enter_format = true;
                    }
                    if se_key == KeyCode::Backspace && m.wb.completion.open {
                        let prefix = extract_identifier_prefix(&m.wb.tabs[active_idx]);
                        if prefix.is_empty() {
                            m.wb.completion.open = false;
                            m.wb.completion.auto_trigger_at = None;
                        } else if (m.wb.tabs[active_idx].editor.cursor_position().column.max(0)
                            as usize)
                            < m.wb.completion.anchor_col
                        {
                            m.wb.completion.auto_trigger_at = Some(Instant::now());
                        }
                    }
                    text_changed = true;
                }
                if trigger_enter_format {
                    let p = m.wb.tabs[active_idx].editor.cursor_position();
                    m.wb.maybe_request_on_type_format(
                        active_idx,
                        p.line.max(0) as usize,
                        p.column.max(0) as usize,
                        "\n".to_string(),
                    );
                }
                m.wb.poll_document_highlights(active_idx);
                cx.notify();
            }
        });

        if text_changed {
            window.notify_text_input_changed(&self.focus_handle);
        } else if sel_changed {
            window.notify_text_selection_changed(&self.focus_handle);
        }
    }
}

impl Focusable for EditorInputTarget {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for EditorInputTarget {
    fn text_for_range(
        &mut self,
        _range: Range<usize>,
        _adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let m = self.model.read(cx);
        let tab = m.wb.active_tab.and_then(|i| m.wb.tabs.get(i))?;
        if !tab.ime_preedit.is_empty() {
            Some(tab.ime_preedit.clone())
        } else {
            Some(String::new())
        }
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let m = self.model.read(cx);
        let tab = m.wb.active_tab.and_then(|i| m.wb.tabs.get(i))?;
        let preedit_len = tab.ime_preedit.encode_utf16().count();
        Some(UTF16Selection {
            range: preedit_len..preedit_len,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let m = self.model.read(cx);
        let tab = m.wb.active_tab.and_then(|i| m.wb.tabs.get(i))?;
        if tab.ime_preedit.is_empty() {
            None
        } else {
            Some(0..tab.ime_preedit.encode_utf16().count())
        }
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        self.model.update(cx, |m, cx| {
            if let Some(idx) = m.wb.active_tab
                && let Some(tab) = m.wb.tabs.get_mut(idx)
                && !tab.ime_preedit.is_empty()
            {
                tab.ime_preedit.clear();
                changed = true;
                cx.notify();
            }
        });
        if changed {
            window.notify_text_input_changed(&self.focus_handle);
        }
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text_owned = text.to_string();
        self.model.update(cx, |m, cx| {
            let Some(active_idx) = m.wb.active_tab else {
                return;
            };
            if active_idx >= m.wb.tabs.len() {
                return;
            }
            let trigger_chars = m
                .wb
                .ready_lsp_client(&m.wb.tabs[active_idx])
                .map(|(_, _, c)| c.trigger_characters().to_vec())
                .unwrap_or_default();
            let mut measurer = m.measurer(cx);
            m.wb.hover.open = false;
            m.wb.hover.popup_rect = None;
            let was_ime = !m.wb.tabs[active_idx].ime_preedit.is_empty();
            m.wb.tabs[active_idx].ime_preedit.clear();

            if !text_owned.is_empty()
                && !text_owned.chars().all(|c| c.is_control())
                && let Ok(res) =
                    m.wb.tabs[active_idx]
                        .editor
                        .insert_text(&text_owned, &mut measurer)
            {
                Self::apply_action_result(&mut m.wb.tabs[active_idx], &res);
                Self::ensure_cursor_comfort(&mut m.wb.tabs[active_idx], &mut measurer);

                let pos = m.wb.tabs[active_idx].editor.cursor_position();
                let line_u = pos.line.max(0) as usize;
                let col_u = pos.column.max(0) as usize;

                if was_ime {
                    m.wb.completion.open = false;
                    m.wb.completion.auto_trigger_at = None;
                } else {
                    if text_owned.chars().count() == 1 {
                        m.wb.maybe_request_on_type_format(
                            active_idx,
                            line_u,
                            col_u,
                            text_owned.clone(),
                        );
                    }
                    if text_owned == "(" || text_owned == "," {
                        m.wb.request_lsp_signature_help(
                            active_idx,
                            line_u,
                            col_u,
                            Some(text_owned.clone()),
                            text_owned == ",",
                        );
                    } else if text_owned == ")" {
                        m.wb.signature_help.open = false;
                    }

                    if trigger_chars.iter().any(|tc| tc == &text_owned) {
                        m.wb.completion.auto_trigger_at = None;
                        m.wb.request_lsp_completion(
                            active_idx,
                            line_u,
                            col_u,
                            Some(text_owned.clone()),
                            false,
                        );
                    } else if text_owned
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        let prefix = extract_identifier_prefix(&m.wb.tabs[active_idx]);
                        let valid_ident = prefix
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
                        if valid_ident {
                            let needs_query = !m.wb.completion.open
                                || m.wb.completion.tab_path != m.wb.tabs[active_idx].path
                                || m.wb.completion.anchor_line != line_u
                                || filter_completion_indices(&m.wb.completion.items, &prefix)
                                    .is_empty();
                            if needs_query {
                                m.wb.completion.auto_trigger_at = Some(Instant::now());
                            }
                        }
                    } else {
                        m.wb.completion.open = false;
                        m.wb.completion.auto_trigger_at = None;
                    }
                }
            }
            m.wb.refresh_sweetline_for_tab(active_idx);
            cx.notify();
        });
        window.notify_text_input_changed(&self.focus_handle);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = new_text.to_string();
        self.model.update(cx, |m, cx| {
            if let Some(idx) = m.wb.active_tab
                && let Some(tab) = m.wb.tabs.get_mut(idx)
            {
                tab.ime_preedit = s;
                tab.cursor_blink_epoch = Instant::now();
                cx.notify();
            }
        });
        window.notify_text_input_changed(&self.focus_handle);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let m = self.model.read(cx);
        let mut measurer = m.measurer(cx);
        let fallback_h = measurer.font_metrics().line_height();
        let tab = m.wb.active_tab.and_then(|i| m.wb.tabs.get(i))?;
        let (x, y, h) = tab.editor.cursor_rect();
        Some(Bounds::new(
            point(
                element_bounds.origin.x + px(x),
                element_bounds.origin.y + px(y),
            ),
            size(px(2.0), px(h.max(fallback_h))),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(0)
    }
}

/// Evaluates background editor timers (debounced auto-completion, mouse-dwell hover, document
/// highlights, viewport LSP enhancements, and SweetLine incremental pass).
pub fn tick_editor_timers(m: &mut WorkbenchModel, cx: &App) -> bool {
    let mut changed = false;
    let Some(active_idx) = m.wb.active_tab else {
        return false;
    };
    if active_idx >= m.wb.tabs.len() {
        return false;
    }

    // 1. Debounced auto-completion after identifier typing (80ms)
    if let Some(since) = m.wb.completion.auto_trigger_at
        && since.elapsed() >= Duration::from_millis(80)
    {
        m.wb.completion.auto_trigger_at = None;
        let prefix = extract_identifier_prefix(&m.wb.tabs[active_idx]);
        if prefix
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        {
            let pos = m.wb.tabs[active_idx].editor.cursor_position();
            m.wb.request_lsp_completion(
                active_idx,
                pos.line.max(0) as usize,
                pos.column.max(0) as usize,
                None,
                false,
            );
            changed = true;
        }
    }

    // 2. Mouse-dwell LSP Hover & Diagnostics (320ms)
    if !m.wb.completion.open
        && !m.wb.tabs[active_idx].mouse_primary_down
        && let (Some(since), Some(pos_arr), Some(bounds)) = (
            m.wb.hover.pointer_still_since,
            m.wb.hover.pointer_pos,
            m.last_editor_bounds,
        )
        && since.elapsed() >= Duration::from_millis(320)
    {
        let pt = point(px(pos_arr[0]), px(pos_arr[1]));
        if bounds.contains(&pt) {
            let mut measurer = m.measurer(cx);
            let metrics = measurer.font_metrics();
            let font_size = m.wb.config.editor.font_size;
            if let Some(model) = m.wb.tabs[active_idx].render_model.as_ref()
                && let Some((h_line, h_col)) = hit_test_render_model(
                    model,
                    bounds.origin,
                    pt,
                    metrics.line_height(),
                    metrics.ascent,
                    &measurer,
                    &m.font_family,
                    font_size,
                )
                && m.wb.hover.queried_pos != Some((h_line, h_col))
                && has_hover_target_at(&m.wb.tabs[active_idx], h_line, h_col)
            {
                m.wb.hover.queried_pos = Some((h_line, h_col));
                m.wb.request_lsp_hover(active_idx, h_line, h_col, true);
                changed = true;
            }
        }
    }

    // 3. Document highlights, viewport LSP enhancements, and SweetLine incremental budget
    m.wb.poll_document_highlights(active_idx);
    m.wb.poll_viewport_lsp_enhancements(active_idx);
    m.wb.refresh_sweetline_for_tab(active_idx);

    changed
}

/// Custom GPU-accelerated GPUI [`Element`] rendering a [`SweetEditor`](sweeteditor::Editor)
/// [`EditorRenderModel`] via native platform text shaping (`ShapedLine`) and batched GPU quads/paths.
pub struct SweetEditorElement {
    pub model: Entity<WorkbenchModel>,
    pub input_target: Entity<EditorInputTarget>,
}

pub struct EditorPrepaintState {
    hitbox: Hitbox,
    model: Option<Arc<EditorRenderModel>>,
    palette: GpuiPalette,
    font_family: SharedString,
    ui_font_family: SharedString,
    font_size: f32,
    ascent: f32,
    line_height: f32,
    focused: bool,
    blink_epoch: Instant,
    ime_preedit: String,
    pointer_pos: Option<Point<Pixels>>,
    show_real_h_scrollbar: bool,
    cursor_style: CursorStyle,
}

impl Element for SweetEditorElement {
    type RequestLayoutState = ();
    type PrepaintState = EditorPrepaintState;

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name("yare_sweeteditor_canvas".into()))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let vp_w = f32::from(bounds.size.width).round().max(1.0) as i32;
        let vp_h = f32::from(bounds.size.height).round().max(1.0) as i32;
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let focus_handle = self.input_target.read(cx).focus_handle.clone();
        let focused = focus_handle.is_focused(window);

        self.model.update(cx, |m, cx| {
            m.last_editor_bounds = Some(bounds);
            let font_size = m.wb.config.editor.font_size;
            let mut measurer = m.measurer(cx);
            let metrics = measurer.font_metrics();
            let ascent = metrics.ascent;
            let line_height = metrics.line_height();
            let palette = GpuiPalette::from(m.wb.active_theme);
            let font_family = m.font_family.clone();
            let ui_font_family = m.ui_font_family.clone();
            let pointer_pos = m.last_editor_pointer;

            let Some(active_idx) = m.wb.active_tab else {
                return EditorPrepaintState {
                    hitbox,
                    model: None,
                    palette,
                    font_family,
                    ui_font_family,
                    font_size,
                    ascent,
                    line_height,
                    focused,
                    blink_epoch: Instant::now(),
                    ime_preedit: String::new(),
                    pointer_pos,
                    show_real_h_scrollbar: false,
                    cursor_style: CursorStyle::Arrow,
                };
            };
            let Some(tab) = m.wb.tabs.get_mut(active_idx) else {
                return EditorPrepaintState {
                    hitbox,
                    model: None,
                    palette,
                    font_family,
                    ui_font_family,
                    font_size,
                    ascent,
                    line_height,
                    focused,
                    blink_epoch: Instant::now(),
                    ime_preedit: String::new(),
                    pointer_pos,
                    show_real_h_scrollbar: false,
                    cursor_style: CursorStyle::Arrow,
                };
            };

            if tab.last_viewport != (vp_w, vp_h) {
                tab.last_viewport = (vp_w, vp_h);
                let _ = tab.editor.set_viewport(vp_w, vp_h, &mut measurer);
                tab.render_model = None;
            }
            if tab.ensure_cursor_comfort {
                tab.ensure_cursor_comfort = false;
                EditorInputTarget::ensure_cursor_comfort(tab, &mut measurer);
            }
            if let Ok(anim_res) = tab.editor.tick_animations(&mut measurer) {
                if anim_res.needs_redraw || anim_res.scroll_changed {
                    tab.render_model = None;
                }
                if anim_res.animation_flags != 0 {
                    window.request_animation_frame();
                }
            }
            if tab.render_model.is_none()
                && let Ok(model) = tab.editor.build_render_model(&mut measurer)
            {
                tab.render_model = Some(model);
            }

            let scroll_metrics = tab.editor.scroll_metrics().ok();
            let (model_arc, show_real_h_scrollbar, cursor_style) =
                if let Some(rm) = tab.render_model.as_ref() {
                    let show_h = scroll_metrics.as_ref().is_none_or(|sm| {
                        let text_area_w = (sm.viewport_size.width - rm.split_x.max(0.0)).max(0.0);
                        sm.scroll_x > 0.5 || sm.content_size.width > text_area_w + 1.0
                    });
                    let cursor_style = match rm.pointer_cursor_type {
                        PointerCursorType::Text => CursorStyle::IBeam,
                        PointerCursorType::Hand => CursorStyle::PointingHand,
                        PointerCursorType::Default => CursorStyle::Arrow,
                    };
                    (Some(Arc::new(rm.clone())), show_h, cursor_style)
                } else {
                    (None, false, CursorStyle::IBeam)
                };

            EditorPrepaintState {
                hitbox,
                model: model_arc,
                palette,
                font_family,
                ui_font_family,
                font_size,
                ascent,
                line_height,
                focused,
                blink_epoch: tab.cursor_blink_epoch,
                ime_preedit: tab.ime_preedit.clone(),
                pointer_pos,
                show_real_h_scrollbar,
                cursor_style,
            }
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        state: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input_target.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input_target.clone()),
            cx,
        );
        window.set_cursor_style(state.cursor_style, &state.hitbox);

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, state.palette.bg_editor));
            let Some(model) = state.model.as_ref() else {
                return;
            };
            paint_editor_render_model(window, cx, bounds, model, state);
        });
    }
}

fn paint_editor_render_model(
    window: &mut Window,
    cx: &mut App,
    bounds: Bounds<Pixels>,
    model: &EditorRenderModel,
    state: &EditorPrepaintState,
) {
    let origin = bounds.origin;
    let pal = state.palette;
    let line_h = state.line_height;
    let ascent = state.ascent;
    let split_x = model.split_x.max(0.0);

    // 1. Current line highlight across full editor width
    match model.current_line_render_mode {
        CurrentLineRenderMode::Background => {
            let row_bounds = Bounds::new(
                point(origin.x, origin.y + px(model.current_line.y)),
                size(bounds.size.width, px(line_h)),
            );
            window.paint_quad(fill(row_bounds, pal.bg_current_line));
        }
        CurrentLineRenderMode::Border => {
            let row_bounds = Bounds::new(
                point(origin.x, origin.y + px(model.current_line.y)),
                size(bounds.size.width, px(line_h)),
            );
            window.paint_quad(quad(
                row_bounds,
                Corners::default(),
                Hsla::transparent_black(),
                Edges::all(px(1.0)),
                pal.border_strong,
                BorderStyle::Solid,
            ));
        }
        CurrentLineRenderMode::None => {}
    }

    let text_clip = Bounds::new(
        point(origin.x + px(split_x), origin.y),
        size(
            (bounds.size.width - px(split_x)).max(px(0.0)),
            bounds.size.height,
        ),
    );

    window.with_content_mask(Some(ContentMask { bounds: text_clip }), |window| {
        // 2. Range-effect backgrounds
        for item in &model.range_effects {
            let r = Bounds::new(
                point(
                    origin.x + px(item.rect.origin.x),
                    origin.y + px(item.rect.origin.y),
                ),
                size(px(item.rect.width), px(item.rect.height)),
            );
            let bg = if item.style.background_color != 0 {
                argb_to_hsla(item.style.background_color)
            } else {
                Hsla::transparent_black()
            };
            let (bw, bc) = if item.style.border_color != 0 {
                (Edges::all(px(1.0)), argb_to_hsla(item.style.border_color))
            } else {
                (Edges::default(), Hsla::transparent_black())
            };
            if item.style.background_color != 0 || item.style.border_color != 0 {
                window.paint_quad(quad(
                    r,
                    Corners::all(px(2.0)),
                    bg,
                    bw,
                    bc,
                    BorderStyle::Solid,
                ));
            }
        }

        // 3. Structural indent guides
        let guide_color = argb_to_hsla(0x803B_445C_u32 as i32);
        for seg in &model.guide_segments {
            let mut pb = PathBuilder::stroke(px(1.0));
            pb.move_to(point(origin.x + px(seg.start.x), origin.y + px(seg.start.y)));
            pb.line_to(point(origin.x + px(seg.end.x), origin.y + px(seg.end.y)));
            if let Ok(path) = pb.build() {
                window.paint_path(path, guide_color);
            }
        }

        // 4. Visual lines (line bg + batched ShapedLine text + pills/codelens)
        for line in &model.lines {
            if line.line_background_color != 0 {
                let y = origin.y + px(line.line_number_position.y - ascent);
                let lb = Bounds::new(
                    point(text_clip.origin.x, y),
                    size(text_clip.size.width, px(line_h)),
                );
                window.paint_quad(fill(lb, argb_to_hsla(line.line_background_color)));
            }

            for run in &line.runs {
                if run.text.is_empty()
                    || matches!(
                        run.run_type,
                        VisualRunType::CodeLens
                            | VisualRunType::InlayHint
                            | VisualRunType::FoldPlaceholder
                    )
                {
                    continue;
                }
                if run.style.background_color != 0 {
                    let rb = Bounds::new(
                        point(origin.x + px(run.x), origin.y + px(run.y - ascent)),
                        size(px(run.width.max(1.0)), px(line_h)),
                    );
                    window.paint_quad(fill(rb, argb_to_hsla(run.style.background_color)));
                }
            }

            let mut batch: Option<GpuiTextBatch> = None;
            for run in &line.runs {
                if run.text.is_empty() {
                    flush_gpui_text_batch(window, cx, origin, state, batch.take());
                    continue;
                }
                let top_y = run.y - ascent;

                match run.run_type {
                    VisualRunType::CodeLens => {
                        flush_gpui_text_batch(window, cx, origin, state, batch.take());
                        let lens_size = (state.font_size * 0.86).max(10.0);
                        let lens_color = if run.active {
                            pal.accent_blue
                        } else {
                            pal.text_muted
                        };
                        let tr = TextRun {
                            len: run.text.len(),
                            font: font(state.ui_font_family.clone()),
                            color: lens_color,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let shaped = window.text_system().shape_line(
                            SharedString::from(run.text.clone()),
                            px(lens_size),
                            &[tr],
                            None,
                        );
                        let _ = shaped.paint(
                            point(origin.x + px(run.x), origin.y + px(top_y + 1.0)),
                            px(line_h),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                    VisualRunType::InlayHint => {
                        flush_gpui_text_batch(window, cx, origin, state, batch.take());
                        if run.color_value != 0 {
                            let swatch = (line_h - 5.0).clamp(9.0, 14.0);
                            let sx = run.x + ((run.width - swatch) * 0.5).max(1.0);
                            let sy = top_y + (line_h - swatch) * 0.5;
                            let sb = Bounds::new(
                                point(origin.x + px(sx), origin.y + px(sy)),
                                size(px(swatch), px(swatch)),
                            );
                            window.paint_quad(quad(
                                sb,
                                Corners::all(px(2.0)),
                                argb_to_hsla(run.color_value),
                                Edges::all(px(1.0)),
                                pal.border_strong,
                                BorderStyle::Solid,
                            ));
                        } else {
                            let margin = run.margin.max(1.5);
                            let pill_w = (run.width - margin * 2.0).max(8.0);
                            let pill_h = (line_h - 3.0).max(11.0);
                            let pill_bounds = Bounds::new(
                                point(origin.x + px(run.x + margin), origin.y + px(top_y + 1.5)),
                                size(px(pill_w), px(pill_h)),
                            );
                            window.paint_quad(quad(
                                pill_bounds,
                                Corners::all(px(3.0)),
                                pal.bg_elevated.opacity(0.9),
                                Edges::default(),
                                Hsla::transparent_black(),
                                BorderStyle::Solid,
                            ));
                            let hint_size = (state.font_size * 0.88).max(9.5);
                            let tr = TextRun {
                                len: run.text.len(),
                                font: font(state.font_family.clone()),
                                color: pal.text_muted,
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let shaped = window.text_system().shape_line(
                                SharedString::from(run.text.clone()),
                                px(hint_size),
                                &[tr],
                                None,
                            );
                            let text_x = pill_bounds.origin.x
                                + ((pill_bounds.size.width - shaped.width()) * 0.5).max(px(0.0));
                            let _ = shaped.paint(
                                point(text_x, pill_bounds.origin.y),
                                pill_bounds.size.height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    }
                    VisualRunType::FoldPlaceholder => {
                        flush_gpui_text_batch(window, cx, origin, state, batch.take());
                        let trimmed = run.text.trim();
                        let label = if trimmed.is_empty() { "…" } else { trimmed };
                        let margin = run.margin.max(2.0);
                        let pill_w = (run.width - margin * 2.0).max(16.0);
                        let pill_h = (line_h - 3.0).max(12.0);
                        let pill_bounds = Bounds::new(
                            point(origin.x + px(run.x + margin), origin.y + px(top_y + 1.5)),
                            size(px(pill_w), px(pill_h)),
                        );
                        window.paint_quad(quad(
                            pill_bounds,
                            Corners::all(px(3.0)),
                            pal.bg_elevated,
                            Edges::all(px(1.0)),
                            pal.border_strong,
                            BorderStyle::Solid,
                        ));
                        let tr = TextRun {
                            len: label.len(),
                            font: font(state.font_family.clone()),
                            color: pal.text_secondary,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let shaped = window.text_system().shape_line(
                            SharedString::from(label.to_string()),
                            px(state.font_size),
                            &[tr],
                            None,
                        );
                        let text_x = pill_bounds.origin.x
                            + ((pill_bounds.size.width - shaped.width()) * 0.5).max(px(0.0));
                        let _ = shaped.paint(
                            point(text_x, pill_bounds.origin.y),
                            pill_bounds.size.height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                    VisualRunType::Tab => {
                        flush_gpui_text_batch(window, cx, origin, state, batch.take());
                        let single = GpuiTextBatch::new(run, top_y, state);
                        flush_gpui_text_batch(window, cx, origin, state, Some(single));
                    }
                    _ => {
                        let contiguous = batch.as_ref().is_some_and(|b| {
                            (b.top_y - top_y).abs() <= 0.1
                                && (run.x - b.expected_end_x).abs() <= 0.15
                        });
                        if !contiguous {
                            flush_gpui_text_batch(window, cx, origin, state, batch.take());
                        }
                        match batch.as_mut() {
                            Some(b) => b.append(run, state),
                            None => batch = Some(GpuiTextBatch::new(run, top_y, state)),
                        }
                    }
                }
            }
            flush_gpui_text_batch(window, cx, origin, state, batch.take());
        }

        // 5. Range-effect underlines (wavy/dashed/solid diagnostics & IME)
        for item in &model.range_effects {
            let ustyle = RangeEffectUnderlineStyle::from_i32(item.style.underline_style);
            if item.style.underline_color == 0 || ustyle == RangeEffectUnderlineStyle::None {
                continue;
            }
            let color = argb_to_hsla(item.style.underline_color);
            let y = origin.y + px(item.rect.origin.y + item.rect.height - 1.5);
            let x0 = origin.x + px(item.rect.origin.x);
            let x1 = x0 + px(item.rect.width.max(6.0));
            match ustyle {
                RangeEffectUnderlineStyle::Wavy => {
                    let mut pb = PathBuilder::stroke(px(1.2));
                    let step = px(3.0);
                    let amp = px(1.5);
                    let mut x = x0;
                    let mut up = true;
                    pb.move_to(point(x, y));
                    while x < x1 {
                        let next_x = (x + step).min(x1);
                        let mid_x = (x + next_x) * 0.5;
                        let ctrl_y = if up { y - amp } else { y + amp };
                        pb.curve_to(point(next_x, y), point(mid_x, ctrl_y));
                        up = !up;
                        x = next_x;
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, color);
                    }
                }
                RangeEffectUnderlineStyle::Dashed => {
                    let mut pb = PathBuilder::stroke(px(1.2)).dash_array(&[px(3.0), px(2.5)]);
                    pb.move_to(point(x0, y));
                    pb.line_to(point(x1, y));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, color);
                    }
                }
                _ => {
                    let mut pb = PathBuilder::stroke(px(1.4));
                    pb.move_to(point(x0, y));
                    pb.line_to(point(x1, y));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, color);
                    }
                }
            }
        }

        // 6. Caret + IME inline preedit overlay
        if model.cursor.visible && state.focused {
            let elapsed_ms = state.blink_epoch.elapsed().as_millis();
            let caret_on = (elapsed_ms / 530).is_multiple_of(2) || !state.ime_preedit.is_empty();
            let cx_pt = origin.x + px(model.cursor.position.x);
            let cy_pt = origin.y + px(model.cursor.position.y);
            let ch_pt = px(model.cursor.height.max(line_h));
            if caret_on {
                window.paint_quad(fill(
                    Bounds::new(point(cx_pt, cy_pt), size(px(2.0), ch_pt)),
                    pal.editor_caret,
                ));
            }
            if !state.ime_preedit.is_empty() {
                let tr = TextRun {
                    len: state.ime_preedit.len(),
                    font: font(state.font_family.clone()),
                    color: pal.text_bright,
                    background_color: None,
                    underline: Some(UnderlineStyle {
                        color: Some(pal.accent_cyan),
                        thickness: px(1.5),
                        wavy: false,
                    }),
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from(state.ime_preedit.clone()),
                    px(state.font_size),
                    &[tr],
                    None,
                );
                let bg_bounds = Bounds::new(
                    point(cx_pt, cy_pt),
                    size(shaped.width() + px(6.0), px(line_h)),
                );
                window.paint_quad(quad(
                    bg_bounds,
                    Corners::all(px(2.0)),
                    pal.bg_elevated,
                    Edges::all(px(1.0)),
                    pal.border_strong,
                    BorderStyle::Solid,
                ));
                let _ = shaped.paint(
                    point(cx_pt + px(3.0), cy_pt),
                    px(line_h),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }
    });

    // 7. Sticky gutter overlay
    if model.gutter_visible && split_x > 0.0 {
        let gutter_bounds = Bounds::new(origin, size(px(split_x), bounds.size.height));
        window.with_content_mask(Some(ContentMask { bounds: gutter_bounds }), |window| {
            window.paint_quad(fill(gutter_bounds, pal.bg_gutter));

            if model.current_line_render_mode == CurrentLineRenderMode::Background {
                let row_bounds = Bounds::new(
                    point(origin.x, origin.y + px(model.current_line.y)),
                    size(px(split_x), px(line_h)),
                );
                window.paint_quad(fill(row_bounds, pal.bg_current_line));
            }

            let active_line = model.cursor.text_position.line;
            let mut last_drawn_num = -1;
            for line in &model.lines {
                if line.line_number < 0 || line.line_number == last_drawn_num {
                    continue;
                }
                last_drawn_num = line.line_number;
                let color = if line.logical_line == active_line {
                    pal.editor_line_number_active
                } else {
                    pal.editor_line_number
                };
                let num_text = line.line_number.to_string();
                let tr = TextRun {
                    len: num_text.len(),
                    font: font(state.font_family.clone()),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from(num_text),
                    px(state.font_size),
                    &[tr],
                    None,
                );
                let _ = shaped.paint(
                    point(
                        origin.x + px(line.line_number_position.x),
                        origin.y + px(line.line_number_position.y - ascent),
                    ),
                    px(line_h),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }

            for marker in &model.fold_markers {
                if marker.fold_state == FoldState::None {
                    continue;
                }
                let mr = Bounds::new(
                    point(
                        origin.x + px(marker.rect.origin.x),
                        origin.y + px(marker.rect.origin.y),
                    ),
                    size(px(marker.rect.width), px(marker.rect.height)),
                );
                let hovered = state.pointer_pos.is_some_and(|p| mr.contains(&p));
                let expanded = marker.fold_state == FoldState::Expanded;
                let color = if hovered {
                    pal.text_bright
                } else if !expanded {
                    pal.text_primary
                } else {
                    pal.text_secondary
                };
                paint_fold_chevron(window, mr.center(), expanded, 6.8, color);
            }
        });

        if model.split_line_visible {
            window.paint_quad(fill(
                Bounds::new(
                    point(origin.x + px(split_x), origin.y),
                    size(px(1.0), bounds.size.height),
                ),
                pal.border_subtle,
            ));
        }
    }

    // 8. Scrollbars
    paint_scrollbar(
        window,
        origin,
        &model.vertical_scrollbar,
        true,
        state.pointer_pos,
        pal,
    );
    if state.show_real_h_scrollbar {
        paint_scrollbar(
            window,
            origin,
            &model.horizontal_scrollbar,
            false,
            state.pointer_pos,
            pal,
        );
    }
}

struct GpuiTextBatch {
    start_x: f32,
    top_y: f32,
    expected_end_x: f32,
    text: String,
    runs: Vec<TextRun>,
}

impl GpuiTextBatch {
    fn new(run: &VisualRun, top_y: f32, state: &EditorPrepaintState) -> Self {
        let mut batch = Self {
            start_x: run.x,
            top_y,
            expected_end_x: run.x,
            text: String::new(),
            runs: Vec::new(),
        };
        batch.append(run, state);
        batch
    }

    fn append(&mut self, run: &VisualRun, state: &EditorPrepaintState) {
        let text_run = visual_run_to_gpui_text_run(run, state);
        self.text.push_str(&run.text);
        if let Some(last) = self.runs.last_mut()
            && last.font == text_run.font
            && last.color == text_run.color
            && last.underline == text_run.underline
            && last.strikethrough == text_run.strikethrough
        {
            last.len += text_run.len;
        } else {
            self.runs.push(text_run);
        }
        self.expected_end_x = run.x + run.width;
    }
}

fn visual_run_to_gpui_text_run(run: &VisualRun, state: &EditorPrepaintState) -> TextRun {
    let pal = state.palette;
    let mut color = if run.style.color != 0 {
        argb_to_hsla(run.style.color)
    } else {
        pal.editor_foreground
    };
    if run.run_type == VisualRunType::PhantomText {
        color = color.opacity(0.5);
    } else if run.run_type == VisualRunType::Whitespace || run.run_type == VisualRunType::Tab {
        color = pal.text_muted;
    }

    let underline = if run.run_type == VisualRunType::Link {
        Some(UnderlineStyle {
            color: Some(if run.active {
                pal.accent_blue
            } else {
                color.opacity(0.75)
            }),
            thickness: px(1.0),
            wavy: false,
        })
    } else {
        None
    };

    let strikethrough = if (run.style.font_style & sweeteditor::FONT_STYLE_STRIKETHROUGH) != 0 {
        Some(StrikethroughStyle {
            color: Some(color),
            thickness: px(1.0),
        })
    } else {
        None
    };

    TextRun {
        len: run.text.len(),
        font: font_for_sweeteditor_style(&state.font_family, run.style.font_style),
        color,
        background_color: None,
        underline,
        strikethrough,
    }
}

fn flush_gpui_text_batch(
    window: &mut Window,
    cx: &mut App,
    origin: Point<Pixels>,
    state: &EditorPrepaintState,
    batch: Option<GpuiTextBatch>,
) {
    let Some(batch) = batch else {
        return;
    };
    if batch.text.is_empty() || batch.runs.is_empty() {
        return;
    }
    let shaped: ShapedLine = window.text_system().shape_line(
        SharedString::from(batch.text),
        px(state.font_size),
        &batch.runs,
        None,
    );
    let _ = shaped.paint(
        point(origin.x + px(batch.start_x), origin.y + px(batch.top_y)),
        px(state.line_height),
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

fn paint_fold_chevron(
    window: &mut Window,
    center: Point<Pixels>,
    expanded: bool,
    size_px: f32,
    color: Hsla,
) {
    let half = px(size_px * 0.5);
    let mut pb = PathBuilder::stroke(px(1.4));
    if expanded {
        pb.move_to(point(center.x - half, center.y - half * 0.45));
        pb.line_to(point(center.x, center.y + half * 0.55));
        pb.line_to(point(center.x + half, center.y - half * 0.45));
    } else {
        pb.move_to(point(center.x - half * 0.45, center.y - half));
        pb.line_to(point(center.x + half * 0.55, center.y));
        pb.line_to(point(center.x - half * 0.45, center.y + half));
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn paint_scrollbar(
    window: &mut Window,
    origin: Point<Pixels>,
    sb: &ScrollbarModel,
    is_vertical: bool,
    pointer_pos: Option<Point<Pixels>>,
    pal: GpuiPalette,
) {
    if !sb.visible || sb.alpha <= 0.01 || sb.track.width <= 0.0 || sb.track.height <= 0.0 {
        return;
    }
    let track = Bounds::new(
        point(
            origin.x + px(sb.track.origin.x),
            origin.y + px(sb.track.origin.y),
        ),
        size(px(sb.track.width), px(sb.track.height)),
    );
    if pal.scrollbar_track.a > 0.0 {
        window.paint_quad(fill(track, pal.scrollbar_track.opacity(sb.alpha)));
    }
    let hovered = pointer_pos.is_some_and(|p| track.contains(&p));
    let (dx, dy) = if is_vertical { (1.5, 0.5) } else { (0.5, 1.5) };
    let thumb = Bounds::new(
        point(
            origin.x + px(sb.thumb.origin.x + dx),
            origin.y + px(sb.thumb.origin.y + dy),
        ),
        size(
            px((sb.thumb.width - dx * 2.0).max(2.0)),
            px((sb.thumb.height - dy * 2.0).max(2.0)),
        ),
    );
    let base = if sb.thumb_active {
        pal.scrollbar_thumb_active
    } else if hovered {
        pal.scrollbar_thumb_hover
    } else {
        pal.scrollbar_thumb
    };
    window.paint_quad(quad(
        thumb,
        Corners::all(px(3.5)),
        base.opacity(sb.alpha),
        Edges::default(),
        Hsla::transparent_black(),
        BorderStyle::Solid,
    ));
}

/// Maps a window pointer coordinate to `(logical_line, utf16_col)` using SweetEditor's visible
/// `EditorRenderModel` runs without mutating the active caret.
#[allow(clippy::too_many_arguments)]
pub fn hit_test_render_model(
    model: &EditorRenderModel,
    origin: Point<Pixels>,
    pointer: Point<Pixels>,
    line_height: f32,
    ascent: f32,
    measurer: &GpuiTextMeasurer,
    font_family: &SharedString,
    font_size: f32,
) -> Option<(usize, usize)> {
    let local_x = f32::from(pointer.x - origin.x);
    let local_y = f32::from(pointer.y - origin.y);
    if local_x < model.split_x {
        return None;
    }

    let mut target_idx = None;
    for (idx, vline) in model.lines.iter().enumerate() {
        if vline.kind != VisualLineKind::Content || vline.logical_line < 0 {
            continue;
        }
        let baseline_y = vline
            .runs
            .first()
            .map(|r| r.y)
            .unwrap_or(vline.line_number_position.y);
        let top = baseline_y - ascent;
        if local_y >= top && local_y < top + line_height {
            target_idx = Some(idx);
            break;
        }
    }
    let idx = target_idx?;
    let vline = &model.lines[idx];
    let logical_line = vline.logical_line as usize;

    let mut col_u16 = 0usize;
    for prev in &model.lines[..idx] {
        if prev.kind == VisualLineKind::Content && prev.logical_line == vline.logical_line {
            for r in &prev.runs {
                if is_document_run(r.run_type) {
                    col_u16 += r.text.encode_utf16().count();
                }
            }
        }
    }

    for run in &vline.runs {
        if !is_document_run(run.run_type) {
            continue;
        }
        let run_u16_len = run.text.encode_utf16().count();
        if local_x >= run.x && local_x <= run.x + run.width.max(1.0) {
            let rel_x = (local_x - run.x).max(0.0);
            if run.text.is_empty() {
                return Some((logical_line, col_u16));
            }
            let f = font_for_sweeteditor_style(font_family, run.style.font_style);
            let mut acc_x = 0.0f32;
            let mut acc_u16 = 0usize;
            for ch in run.text.chars() {
                let cw = if run.run_type == VisualRunType::Tab {
                    run.width
                } else {
                    measurer
                        .measure_with_font(&ch.to_string(), f.clone(), font_size)
                        .max(1.0)
                };
                if rel_x < acc_x + cw {
                    return Some((logical_line, col_u16 + acc_u16));
                }
                acc_x += cw;
                acc_u16 += ch.len_utf16();
            }
            return Some((logical_line, col_u16 + run_u16_len.saturating_sub(1)));
        }
        col_u16 += run_u16_len;
    }
    None
}

fn is_document_run(rt: VisualRunType) -> bool {
    matches!(
        rt,
        VisualRunType::Text | VisualRunType::Whitespace | VisualRunType::Tab | VisualRunType::Link
    )
}

fn has_hover_target_at(tab: &EditorTab, line: usize, col: usize) -> bool {
    if tab
        .diagnostics
        .iter()
        .any(|d| d.range.start.line as usize <= line && line <= d.range.end.line as usize)
    {
        return true;
    }
    let Some(doc) = tab.editor.document() else {
        return false;
    };
    let text = doc.text_utf8();
    let Some(raw_line) = text.split('\n').nth(line) else {
        return false;
    };
    let clean = raw_line.strip_suffix('\r').unwrap_or(raw_line);
    let byte_idx = utf16_col_to_byte_idx(clean, col);
    clean[byte_idx..]
        .chars()
        .next()
        .is_some_and(|ch| !ch.is_whitespace())
}

pub fn filter_completion_indices(items: &[LspCompletionItem], prefix: &str) -> Vec<usize> {
    if prefix.is_empty() {
        return (0..items.len()).collect();
    }
    let lower = prefix.to_ascii_lowercase();
    let mut prefix_matches = Vec::new();
    let mut contains_matches = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let candidate = item.filter_text.to_ascii_lowercase();
        if candidate.starts_with(&lower) {
            prefix_matches.push(idx);
        } else if candidate.contains(&lower) {
            contains_matches.push(idx);
        }
    }
    prefix_matches.extend(contains_matches);
    prefix_matches
}

fn map_modifiers(mods: Modifiers) -> u8 {
    let mut out = MODIFIER_NONE;
    if mods.shift {
        out |= MODIFIER_SHIFT;
    }
    if mods.control {
        out |= MODIFIER_CTRL;
    }
    if mods.alt {
        out |= MODIFIER_ALT;
    }
    if mods.platform {
        out |= MODIFIER_META;
    }
    out
}

fn map_special_key(key: &str) -> Option<KeyCode> {
    match key {
        "backspace" => Some(KeyCode::Backspace),
        "tab" => Some(KeyCode::Tab),
        "enter" => Some(KeyCode::Enter),
        "escape" => Some(KeyCode::Escape),
        "pageup" => Some(KeyCode::PageUp),
        "pagedown" => Some(KeyCode::PageDown),
        "end" => Some(KeyCode::End),
        "home" => Some(KeyCode::Home),
        "left" => Some(KeyCode::Left),
        "up" => Some(KeyCode::Up),
        "right" => Some(KeyCode::Right),
        "down" => Some(KeyCode::Down),
        "delete" => Some(KeyCode::Delete),
        _ => None,
    }
}
