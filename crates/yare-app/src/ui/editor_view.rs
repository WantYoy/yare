use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Event, FontId, Id, ImeEvent, Key, Modifiers, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use sweeteditor::{
    CurrentLineRenderMode, EditorActionResult, EditorRenderModel, FoldState, FontMetrics,
    GestureEvent, GestureEventType, KeyCode, MODIFIER_ALT, MODIFIER_CTRL, MODIFIER_META,
    MODIFIER_NONE, MODIFIER_SHIFT, PointerCursorType, RangeEffectUnderlineStyle, TextMeasurer,
    VisualRunType,
};

use crate::state::{EditorTab, FindBarState};
use crate::ui::theme;

/// Implements SweetEditor's `TextMeasurer` against egui's font shaping engine.
pub struct EguiTextMeasurer<'a> {
    ctx: &'a egui::Context,
    font_size: f32,
    cached_row_height: Option<f32>,
}

impl<'a> EguiTextMeasurer<'a> {
    pub fn new(ctx: &'a egui::Context, font_size: f32) -> Self {
        Self {
            ctx,
            font_size,
            cached_row_height: None,
        }
    }

    fn row_height(&mut self) -> f32 {
        if let Some(h) = self.cached_row_height {
            return h;
        }
        let font_id = FontId::monospace(self.font_size);
        let h = self
            .ctx
            .fonts_mut(|fonts| fonts.row_height(&font_id))
            .max(self.font_size * 1.25);
        self.cached_row_height = Some(h);
        h
    }
}

impl TextMeasurer for EguiTextMeasurer<'_> {
    fn measure_text_width(&mut self, text: &str, _font_style: i32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let font_id = FontId::monospace(self.font_size);
        self.ctx.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(text.to_string(), font_id, Color32::WHITE)
                .size()
                .x
        })
    }

    fn font_metrics(&mut self) -> FontMetrics {
        let row_h = self.row_height();
        let ascent = (row_h * 0.78).max(1.0);
        let descent = (row_h - ascent).max(1.0);
        FontMetrics { ascent, descent }
    }
}

pub struct EditorViewOutput {
    pub save_requested: bool,
    pub open_find: bool,
    pub open_replace: bool,
    pub zoom_delta: f32,
    pub toggle_wrap: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn show_editor_view(
    ui: &mut egui::Ui,
    tab: &mut EditorTab,
    find_bar: &mut FindBarState,
    font_size: f32,
    wrap_lines: bool,
    remote_label: Option<&str>,
    editor_focus_id: Id,
    request_focus: bool,
) -> EditorViewOutput {
    let mut output = EditorViewOutput {
        save_requested: false,
        open_find: false,
        open_replace: false,
        zoom_delta: 0.0,
        toggle_wrap: false,
    };

    let ctx = ui.ctx().clone();
    let mut measurer = EguiTextMeasurer::new(&ctx, font_size);
    let metrics = measurer.font_metrics();
    let ascent = metrics.ascent;
    let line_height = metrics.line_height();

    // VS Code-style slim breadcrumb strip
    show_breadcrumb_bar(ui, tab, wrap_lines, remote_label, &mut output);

    // Floating Find / Replace bar inside top-right of the editor area
    if find_bar.open {
        show_find_bar(ui, tab, find_bar, &mut measurer);
    }

    let avail = ui.available_size().max(egui::vec2(64.0, 64.0));
    let (_, rect) = ui.allocate_space(avail);
    let response = ui.interact(rect, editor_focus_id, Sense::click_and_drag());

    // Sync SweetEditor viewport whenever size changes
    let vp_w = rect.width().round().max(1.0) as i32;
    let vp_h = rect.height().round().max(1.0) as i32;
    if tab.last_viewport != (vp_w, vp_h) {
        tab.last_viewport = (vp_w, vp_h);
        let _ = tab.editor.set_viewport(vp_w, vp_h, &mut measurer);
        tab.render_model = None;
    }

    if (request_focus
        || response.clicked()
        || response.drag_started()
        || response.secondary_clicked()
        || response.is_pointer_button_down_on())
        && !response.has_focus()
    {
        response.request_focus();
        tab.cursor_blink_epoch = Instant::now();
    } else if response.gained_focus() {
        tab.cursor_blink_epoch = Instant::now();
    }

    let has_focus = response.has_focus();
    if has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                editor_focus_id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }
    let mut needs_rebuild = tab.render_model.is_none();

    // Pointer / Mouse / Wheel forwarding to SweetEditor
    let modifiers = ui.input(|i| map_modifiers(i.modifiers));
    if response.hovered()
        || response.dragged()
        || response.clicked()
        || response.secondary_clicked()
        || response.is_pointer_button_down_on()
    {
        let events = ui.input(|i| i.events.clone());
        for ev in &events {
            match ev {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: mods,
                } if rect.contains(*pos) || (!pressed && response.drag_stopped()) => {
                    let local = *pos - rect.min;
                    let ev_type = match (button, pressed) {
                        (egui::PointerButton::Primary, true) => Some(GestureEventType::MouseDown),
                        (egui::PointerButton::Primary, false) => Some(GestureEventType::MouseUp),
                        (egui::PointerButton::Secondary, true) => {
                            Some(GestureEventType::MouseRightDown)
                        }
                        _ => None,
                    };
                    if let Some(gt) = ev_type {
                        let ge = GestureEvent::mouse(gt, local.x, local.y, map_modifiers(*mods));
                        if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                    }
                }
                Event::PointerMoved(pos) if response.dragged() || (response.hovered() && rect.contains(*pos)) => {
                    let local = *pos - rect.min;
                    let ge = GestureEvent::mouse(
                        GestureEventType::MouseMove,
                        local.x,
                        local.y,
                        modifiers,
                    );
                    if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                        apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                    }
                }
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers: mods,
                    ..
                } if response.hovered() => {
                    if mods.ctrl || mods.command {
                        if delta.y.abs() > f32::EPSILON {
                            output.zoom_delta += if delta.y > 0.0 { 1.0 } else { -1.0 };
                        }
                    } else {
                        let pointer = ui
                            .input(|i| i.pointer.hover_pos())
                            .unwrap_or(rect.center());
                        let local = pointer - rect.min;
                        // Convert MouseWheelUnit into pixels: on Windows/Linux standard mouse
                        // wheels emit MouseWheelUnit::Line (e.g. ±1..3 lines per notch), whereas
                        // trackpads emit MouseWheelUnit::Point.
                        let px_delta = match unit {
                            egui::MouseWheelUnit::Point => *delta,
                            egui::MouseWheelUnit::Line => *delta * (line_height * 2.0).max(40.0),
                            egui::MouseWheelUnit::Page => *delta * rect.height(),
                        };
                        let ge = GestureEvent::wheel(
                            local.x,
                            local.y,
                            px_delta.x,
                            px_delta.y,
                            map_modifiers(*mods),
                        );
                        if let Ok(res) = tab.editor.handle_gesture_event(&ge, &mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Keyboard, Clipboard & IME forwarding when the editor has focus
    if has_focus {
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            match ev {
                Event::Copy => {
                    let sel = tab.editor.selected_text();
                    if !sel.is_empty() {
                        ctx.copy_text(sel);
                    }
                }
                Event::Cut => {
                    let sel = tab.editor.selected_text();
                    if !sel.is_empty() {
                        ctx.copy_text(sel);
                        if let Ok(res) = tab.editor.backspace(&mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                    }
                }
                Event::Paste(text) => {
                    if !text.is_empty()
                        && let Ok(res) = tab.editor.insert_text(&text, &mut measurer)
                    {
                        apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                    }
                }
                Event::Text(text) => {
                    // Ignore control characters (handled via Event::Key)
                    if !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                        tab.ime_preedit.clear();
                        if let Ok(res) = tab.editor.insert_text(&text, &mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                    }
                }
                Event::Ime(ime_ev) => match ime_ev {
                    ImeEvent::Preedit { text, .. } => {
                        tab.ime_preedit = text;
                    }
                    ImeEvent::Commit(s) => {
                        tab.ime_preedit.clear();
                        if !s.is_empty()
                            && let Ok(res) = tab.editor.insert_text(&s, &mut measurer)
                        {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                    }
                    _ => {
                        tab.ime_preedit.clear();
                    }
                },
                Event::Key {
                    key,
                    pressed: true,
                    modifiers: mods,
                    ..
                } => {
                    let ctrl = mods.ctrl || mods.command;
                    if ctrl && key == Key::S {
                        output.save_requested = true;
                        continue;
                    }
                    if ctrl && key == Key::F {
                        output.open_find = true;
                        continue;
                    }
                    if ctrl && key == Key::H {
                        output.open_replace = true;
                        continue;
                    }
                    if ctrl && key == Key::Z && !mods.shift {
                        if let Ok(res) = tab.editor.undo(&mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                        continue;
                    }
                    if ctrl && (key == Key::Y || (key == Key::Z && mods.shift)) {
                        if let Ok(res) = tab.editor.redo(&mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                        continue;
                    }
                    if ctrl && key == Key::A {
                        if let Ok(res) = tab.editor.select_all(&mut measurer) {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                        continue;
                    }

                    if let Some(se_key) = map_special_key(key) {
                        let se_mods = map_modifiers(mods);
                        if let Ok(res) =
                            tab.editor
                                .handle_key_event(se_key, None, se_mods, &mut measurer)
                        {
                            apply_action_result(&ctx, tab, &res, &mut needs_rebuild);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Advance core animations (fling / scrollbar fade / edge scroll)
    if let Ok(anim_res) = tab.editor.tick_animations(&mut measurer) {
        if anim_res.needs_redraw || anim_res.scroll_changed {
            needs_rebuild = true;
        }
        if anim_res.animation_flags != 0 {
            let delay = anim_res.next_animation_delay_ms.max(16) as u64;
            ctx.request_repaint_after(Duration::from_millis(delay));
        }
    }

    if needs_rebuild
        && let Ok(model) = tab.editor.build_render_model(&mut measurer)
    {
        tab.render_model = Some(model);
    }

    // Paint the EditorRenderModel via egui::Painter
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::BG_EDITOR);

    if let Some(model) = &tab.render_model {
        // Set pointer cursor icon hint
        if response.hovered() {
            let icon = match model.pointer_cursor_type {
                PointerCursorType::Text => CursorIcon::Text,
                PointerCursorType::Hand => CursorIcon::PointingHand,
                PointerCursorType::Default => CursorIcon::Default,
            };
            ctx.set_cursor_icon(icon);
        }

        paint_render_model(
            &painter,
            &ctx,
            rect,
            model,
            font_size,
            ascent,
            line_height,
            has_focus,
            tab.cursor_blink_epoch,
            &tab.ime_preedit,
        );

        // Inform OS IME where the caret is so Chinese/CJK candidate boxes track the cursor
        if has_focus {
            let (cx, cy, ch) = tab.editor.cursor_rect();
            let caret_rect = Rect::from_min_size(
                rect.min + egui::vec2(cx, cy),
                egui::vec2(2.0, ch.max(line_height)),
            );
            let to_global = ctx
                .layer_transform_to_global(ui.layer_id())
                .unwrap_or_default();
            ctx.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: to_global * rect,
                    cursor_rect: to_global * caret_rect,
                    should_interrupt_composition: false,
                });
            });
            // Gentle caret blink cadence (only while focused)
            ctx.request_repaint_after(Duration::from_millis(530));
        }
    }

    output
}

#[allow(clippy::too_many_arguments)]
fn paint_render_model(
    painter: &egui::Painter,
    ctx: &egui::Context,
    rect: Rect,
    model: &EditorRenderModel,
    font_size: f32,
    ascent: f32,
    line_height: f32,
    has_focus: bool,
    blink_epoch: Instant,
    ime_preedit: &str,
) {
    let origin = rect.min;
    let font_id = FontId::monospace(font_size);

    // 1. Current line highlight across full editor width
    match model.current_line_render_mode {
        CurrentLineRenderMode::Background => {
            let y = origin.y + model.current_line.y;
            let row_rect = Rect::from_min_size(
                Pos2::new(origin.x, y),
                Vec2::new(rect.width(), line_height),
            );
            painter.rect_filled(row_rect, 0.0, theme::BG_CURRENT_LINE);
        }
        CurrentLineRenderMode::Border => {
            let y = origin.y + model.current_line.y;
            let row_rect = Rect::from_min_size(
                Pos2::new(origin.x, y),
                Vec2::new(rect.width(), line_height),
            );
            painter.rect_stroke(
                row_rect,
                0.0,
                Stroke::new(1.0, theme::BORDER_STRONG),
                StrokeKind::Inside,
            );
        }
        CurrentLineRenderMode::None => {}
    }

    // 2. Range-effect backgrounds (selections, search matches, bracket matches)
    for item in &model.range_effects {
        let r = Rect::from_min_size(
            origin + Vec2::new(item.rect.origin.x, item.rect.origin.y),
            Vec2::new(item.rect.width, item.rect.height),
        );
        if item.style.background_color != 0 {
            painter.rect_filled(r, 2.0, theme::argb_to_color32(item.style.background_color));
        }
        if item.style.border_color != 0 {
            painter.rect_stroke(
                r,
                2.0,
                Stroke::new(1.0, theme::argb_to_color32(item.style.border_color)),
                StrokeKind::Inside,
            );
        }
    }

    // 3. Structural indent guides
    for seg in &model.guide_segments {
        painter.line_segment(
            [
                origin + Vec2::new(seg.start.x, seg.start.y),
                origin + Vec2::new(seg.end.x, seg.end.y),
            ],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x3B, 0x44, 0x5C, 0x80)),
        );
    }

    // 4. Text runs clipped to content region (right of gutter split)
    let text_clip = Rect::from_min_max(
        Pos2::new(origin.x + model.split_x.max(0.0), origin.y),
        rect.max,
    );
    let text_painter = painter.with_clip_rect(text_clip);

    for line in &model.lines {
        if line.line_background_color != 0 {
            let y = origin.y + line.line_number_position.y - ascent;
            text_painter.rect_filled(
                Rect::from_min_size(Pos2::new(text_clip.min.x, y), Vec2::new(text_clip.width(), line_height)),
                0.0,
                theme::argb_to_color32(line.line_background_color),
            );
        }

        for run in &line.runs {
            if run.text.is_empty() {
                continue;
            }
            let top_y = run.y - ascent;
            let pos = origin + Vec2::new(run.x, top_y);

            if run.style.background_color != 0 {
                text_painter.rect_filled(
                    Rect::from_min_size(pos, Vec2::new(run.width.max(1.0), line_height)),
                    0.0,
                    theme::argb_to_color32(run.style.background_color),
                );
            }

            let mut color = if run.style.color != 0 {
                theme::argb_to_color32(run.style.color)
            } else {
                theme::TEXT_PRIMARY
            };
            if run.run_type == VisualRunType::PhantomText {
                color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 128);
            } else if run.run_type == VisualRunType::Whitespace || run.run_type == VisualRunType::Tab
            {
                color = theme::TEXT_MUTED;
            }

            let galley = ctx.fonts_mut(|f| f.layout_no_wrap(run.text.clone(), font_id.clone(), color));
            text_painter.galley(pos, galley, color);

            if (run.style.font_style & sweeteditor::FONT_STYLE_STRIKETHROUGH) != 0 {
                let sy = pos.y + ascent * 0.55;
                text_painter.line_segment(
                    [Pos2::new(pos.x, sy), Pos2::new(pos.x + run.width, sy)],
                    Stroke::new(1.0, color),
                );
            }
        }
    }

    // 5. Range-effect underlines (diagnostics / IME / links)
    for item in &model.range_effects {
        let ustyle = RangeEffectUnderlineStyle::from_i32(item.style.underline_style);
        if item.style.underline_color != 0 && ustyle != RangeEffectUnderlineStyle::None {
            let color = theme::argb_to_color32(item.style.underline_color);
            let y = origin.y + item.rect.origin.y + item.rect.height - 1.5;
            let x0 = origin.x + item.rect.origin.x;
            let x1 = x0 + item.rect.width;
            text_painter.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], Stroke::new(1.5, color));
        }
    }

    // 6. Caret + optional IME preedit composition overlay
    if model.cursor.visible && has_focus {
        let elapsed_ms = blink_epoch.elapsed().as_millis();
        let caret_on = (elapsed_ms / 530).is_multiple_of(2) || !ime_preedit.is_empty();
        if caret_on {
            let cx = origin.x + model.cursor.position.x;
            let cy = origin.y + model.cursor.position.y;
            let ch = model.cursor.height.max(line_height);
            text_painter.rect_filled(
                Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(2.0, ch)),
                0.0,
                theme::ACCENT_BLUE,
            );
        }

        if !ime_preedit.is_empty() {
            let cx = origin.x + model.cursor.position.x;
            let cy = origin.y + model.cursor.position.y;
            let galley = ctx.fonts_mut(|f| {
                f.layout_no_wrap(ime_preedit.to_string(), font_id.clone(), theme::TEXT_PRIMARY)
            });
            let bg_rect = Rect::from_min_size(
                Pos2::new(cx, cy),
                Vec2::new(galley.size().x + 4.0, line_height),
            );
            text_painter.rect_filled(bg_rect, 2.0, theme::BG_ELEVATED);
            text_painter.galley(Pos2::new(cx + 2.0, cy), galley, theme::TEXT_PRIMARY);
            text_painter.line_segment(
                [
                    Pos2::new(bg_rect.min.x, bg_rect.max.y - 1.0),
                    Pos2::new(bg_rect.max.x, bg_rect.max.y - 1.0),
                ],
                Stroke::new(1.5, theme::ACCENT_CYAN),
            );
        }
    }

    // 7. Sticky gutter overlay (line numbers + split line + fold arrows)
    if model.gutter_visible && model.split_x > 0.0 {
        let gutter_rect =
            Rect::from_min_size(origin, Vec2::new(model.split_x, rect.height()));
        painter.rect_filled(gutter_rect, 0.0, theme::BG_GUTTER);

        if model.current_line_render_mode == CurrentLineRenderMode::Background {
            let y = origin.y + model.current_line.y;
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(origin.x, y), Vec2::new(model.split_x, line_height)),
                0.0,
                theme::BG_CURRENT_LINE,
            );
        }

        let active_line = model.cursor.text_position.line;
        let gutter_painter = painter.with_clip_rect(gutter_rect);
        let mut last_drawn_num = -1;
        for line in &model.lines {
            if line.line_number < 0 || line.line_number == last_drawn_num {
                continue;
            }
            last_drawn_num = line.line_number;
            let color = if line.logical_line == active_line {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_MUTED
            };
            let pos = origin
                + Vec2::new(
                    line.line_number_position.x,
                    line.line_number_position.y - ascent,
                );
            let galley = ctx.fonts_mut(|f| {
                f.layout_no_wrap(line.line_number.to_string(), font_id.clone(), color)
            });
            gutter_painter.galley(pos, galley, color);
        }

        for marker in &model.fold_markers {
            if marker.fold_state == FoldState::None {
                continue;
            }
            let r = Rect::from_min_size(
                origin + Vec2::new(marker.rect.origin.x, marker.rect.origin.y),
                Vec2::new(marker.rect.width, marker.rect.height),
            );
            let sym = if marker.fold_state == FoldState::Collapsed {
                "▸"
            } else {
                "▾"
            };
            gutter_painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                sym,
                FontId::proportional(11.0),
                theme::TEXT_SECONDARY,
            );
        }

        if model.split_line_visible {
            let sx = origin.x + model.split_x;
            painter.line_segment(
                [Pos2::new(sx, origin.y), Pos2::new(sx, rect.max.y)],
                Stroke::new(1.0, theme::BORDER_SUBTLE),
            );
        }
    }

    // 8. Scrollbars
    paint_scrollbar(painter, origin, &model.vertical_scrollbar);
    paint_scrollbar(painter, origin, &model.horizontal_scrollbar);
}

fn paint_scrollbar(
    painter: &egui::Painter,
    origin: Pos2,
    sb: &sweeteditor::ScrollbarModel,
) {
    if !sb.visible || sb.track.width <= 0.0 || sb.track.height <= 0.0 {
        return;
    }
    let track = Rect::from_min_size(
        origin + Vec2::new(sb.track.origin.x, sb.track.origin.y),
        Vec2::new(sb.track.width, sb.track.height),
    );
    let thumb = Rect::from_min_size(
        origin + Vec2::new(sb.thumb.origin.x, sb.thumb.origin.y),
        Vec2::new(sb.thumb.width, sb.thumb.height),
    );
    painter.rect_filled(track, 0.0, theme::SCROLLBAR_TRACK);
    let thumb_color = if sb.thumb_active {
        theme::SCROLLBAR_THUMB_ACTIVE
    } else {
        theme::SCROLLBAR_THUMB
    };
    painter.rect_filled(thumb, 3.0, thumb_color);
}

fn show_breadcrumb_bar(
    ui: &mut egui::Ui,
    tab: &EditorTab,
    wrap_lines: bool,
    remote_label: Option<&str>,
    output: &mut EditorViewOutput,
) {
    egui::Frame::new()
        .fill(theme::BG_EDITOR)
        .inner_margin(egui::Margin::symmetric(12, 3))
        .stroke(Stroke::new(0.0, Color32::TRANSPARENT))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (origin_tag, origin_color) = match &tab.source {
                    crate::state::TabSource::Remote(_) => {
                        (remote_label.unwrap_or("Remote"), theme::ACCENT_CYAN)
                    }
                    crate::state::TabSource::Local(_) => ("Local", theme::TEXT_SECONDARY),
                    crate::state::TabSource::Untitled { .. } => ("Scratch", theme::ACCENT_AMBER),
                };
                ui.label(RichText::new(origin_tag).size(11.5).color(origin_color));
                ui.label(RichText::new("›").size(11.5).color(theme::TEXT_MUTED));

                let segments: Vec<&str> = tab
                    .path
                    .split(['/', '\\'])
                    .filter(|s| !s.is_empty())
                    .collect();
                let start = segments.len().saturating_sub(4);
                if start > 0 {
                    ui.label(RichText::new("…").size(11.5).color(theme::TEXT_MUTED));
                    ui.label(RichText::new("›").size(11.5).color(theme::TEXT_MUTED));
                }
                for (i, seg) in segments[start..].iter().enumerate() {
                    let is_last = start + i + 1 == segments.len();
                    let color = if is_last {
                        theme::TEXT_PRIMARY
                    } else {
                        theme::TEXT_SECONDARY
                    };
                    ui.label(RichText::new(*seg).size(11.5).color(color));
                    if !is_last {
                        ui.label(RichText::new("›").size(11.5).color(theme::TEXT_MUTED));
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let wrap_text = if wrap_lines { "Wrap: On" } else { "Wrap: Off" };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(wrap_text)
                                    .size(11.0)
                                    .color(if wrap_lines {
                                        theme::TEXT_BRIGHT
                                    } else {
                                        theme::TEXT_SECONDARY
                                    }),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Toggle Word Wrap (Alt+Z)")
                        .clicked()
                    {
                        output.toggle_wrap = true;
                    }
                });
            });
        });
    let line_rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [
            Pos2::new(line_rect.min.x, line_rect.min.y),
            Pos2::new(line_rect.max.x, line_rect.min.y),
        ],
        Stroke::new(1.0, theme::BORDER_SUBTLE),
    );
}

fn show_find_bar(
    ui: &mut egui::Ui,
    tab: &mut EditorTab,
    find_bar: &mut FindBarState,
    measurer: &mut EguiTextMeasurer<'_>,
) {
    egui::Frame::new()
        .fill(theme::BG_ELEVATED)
        .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Find:").size(12.0).color(theme::TEXT_SECONDARY));
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut find_bar.query)
                        .desired_width(210.0)
                        .hint_text("Search pattern..."),
                );
                if find_bar.request_focus {
                    resp.request_focus();
                    find_bar.request_focus = false;
                }

                let mut trigger_search = resp.changed();
                if ui
                    .selectable_label(find_bar.options.case_sensitive, "Aa")
                    .on_hover_text("Match case")
                    .clicked()
                {
                    find_bar.options.case_sensitive = !find_bar.options.case_sensitive;
                    trigger_search = true;
                }
                if ui
                    .selectable_label(find_bar.options.whole_word, "W")
                    .on_hover_text("Whole word")
                    .clicked()
                {
                    find_bar.options.whole_word = !find_bar.options.whole_word;
                    trigger_search = true;
                }
                if ui
                    .selectable_label(find_bar.options.use_regex, ".*")
                    .on_hover_text("Regular expression")
                    .clicked()
                {
                    find_bar.options.use_regex = !find_bar.options.use_regex;
                    trigger_search = true;
                }

                if trigger_search {
                    if find_bar.query.is_empty() {
                        let _ = tab.editor.clear_search();
                        find_bar.last_state = None;
                    } else {
                        let _ = tab.editor.search(&find_bar.query, &find_bar.options, measurer);
                        find_bar.last_state = tab.editor.search_state().ok();
                    }
                    tab.render_model = None;
                }

                let enter_next =
                    resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.small_button("Prev").clicked() {
                    let _ = tab.editor.find_previous_search_match(measurer);
                    find_bar.last_state = tab.editor.search_state().ok();
                    tab.render_model = None;
                }
                if ui.small_button("Next").clicked() || enter_next {
                    let _ = tab.editor.find_next_search_match(measurer);
                    find_bar.last_state = tab.editor.search_state().ok();
                    tab.render_model = None;
                }

                if let Some(st) = &find_bar.last_state {
                    let counter = if st.match_count == 0 {
                        "0 matches".to_string()
                    } else {
                        format!("{}/{}", st.current_index + 1, st.match_count)
                    };
                    ui.label(
                        RichText::new(counter)
                            .size(11.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                }

                if ui
                    .selectable_label(find_bar.show_replace, "Replace")
                    .clicked()
                {
                    find_bar.show_replace = !find_bar.show_replace;
                }

                if ui.small_button("×").clicked()
                    || ui.input(|i| i.key_pressed(Key::Escape))
                {
                    find_bar.open = false;
                    let _ = tab.editor.clear_search();
                    find_bar.last_state = None;
                    tab.render_model = None;
                }
            });

            if find_bar.show_replace {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("With:")
                            .size(12.0)
                            .color(theme::TEXT_SECONDARY),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut find_bar.replace_with)
                            .desired_width(210.0)
                            .hint_text("Replacement text..."),
                    );
                    if ui.small_button("Replace").clicked()
                        && let Ok(res) = tab
                            .editor
                            .replace_current_search_match(&find_bar.replace_with, measurer)
                    {
                        if !res.text_changes.is_empty() {
                            tab.dirty = true;
                            tab.needs_highlight = true;
                            tab.last_edit_at = Some(Instant::now());
                        }
                        find_bar.last_state = tab.editor.search_state().ok();
                        tab.render_model = None;
                    }
                    if ui.small_button("Replace All").clicked()
                        && let Ok(res) = tab
                            .editor
                            .replace_all_search_matches(&find_bar.replace_with, measurer)
                    {
                        if !res.text_changes.is_empty() {
                            tab.dirty = true;
                            tab.needs_highlight = true;
                            tab.last_edit_at = Some(Instant::now());
                        }
                        find_bar.last_state = tab.editor.search_state().ok();
                        tab.render_model = None;
                    }
                });
            }
        });
}

fn apply_action_result(
    ctx: &egui::Context,
    tab: &mut EditorTab,
    res: &EditorActionResult,
    needs_rebuild: &mut bool,
) {
    if res.needs_redraw || res.cursor_changed || res.selection_changed || res.scroll_changed {
        *needs_rebuild = true;
    }
    if res.cursor_changed || !res.text_changes.is_empty() {
        tab.cursor_blink_epoch = Instant::now();
    }
    if !res.text_changes.is_empty() {
        tab.dirty = true;
        tab.needs_highlight = true;
        tab.last_edit_at = Some(Instant::now());
    }
    if res.animation_flags != 0 {
        let delay = res.next_animation_delay_ms.max(16) as u64;
        ctx.request_repaint_after(Duration::from_millis(delay));
    }
}

fn map_modifiers(mods: Modifiers) -> u8 {
    let mut out = MODIFIER_NONE;
    if mods.shift {
        out |= MODIFIER_SHIFT;
    }
    if mods.ctrl {
        out |= MODIFIER_CTRL;
    }
    if mods.alt {
        out |= MODIFIER_ALT;
    }
    if mods.mac_cmd {
        out |= MODIFIER_META;
    }
    out
}

fn map_special_key(key: Key) -> Option<KeyCode> {
    match key {
        Key::Backspace => Some(KeyCode::Backspace),
        Key::Tab => Some(KeyCode::Tab),
        Key::Enter => Some(KeyCode::Enter),
        Key::Escape => Some(KeyCode::Escape),
        Key::PageUp => Some(KeyCode::PageUp),
        Key::PageDown => Some(KeyCode::PageDown),
        Key::End => Some(KeyCode::End),
        Key::Home => Some(KeyCode::Home),
        Key::ArrowLeft => Some(KeyCode::Left),
        Key::ArrowUp => Some(KeyCode::Up),
        Key::ArrowRight => Some(KeyCode::Right),
        Key::ArrowDown => Some(KeyCode::Down),
        Key::Delete => Some(KeyCode::Delete),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweeteditor::{Document, Editor, EditorOptions};

    fn make_test_tab(ctx: &egui::Context, initial_text: &str) -> EditorTab {
        let mut measurer = EguiTextMeasurer::new(ctx, 14.0);
        let mut editor = Editor::new(&EditorOptions::default(), &mut measurer);
        let doc = Document::from_utf8(initial_text);
        editor.set_document(doc, &mut measurer).unwrap();
        EditorTab {
            source: crate::state::TabSource::Local(std::path::PathBuf::from("/srv/test.rs")),
            path: "/srv/test.rs".to_string(),
            title: "test.rs".to_string(),
            language: None,
            editor,
            render_model: None,
            dirty: false,
            saving: false,
            needs_highlight: false,
            last_edit_at: None,
            last_viewport: (0, 0),
            ime_preedit: String::new(),
            cursor_blink_epoch: Instant::now(),
        }
    }

    #[test]
    fn editor_view_retains_focus_and_accepts_text_and_ime_across_frames() {
        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_real_editor_canvas");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 420.0));
        let mut tab = make_test_tab(&ctx, "");
        let mut find_bar = FindBarState::default();

        let run_frame = |tab: &mut EditorTab,
                         find_bar: &mut FindBarState,
                         raw_input: egui::RawInput,
                         request_focus: bool|
         -> (bool, bool) {
            let mut out = ctx.run_ui(raw_input, |ui| {
                egui::Panel::top("test_tab_strip").show(ui, |ui| {
                    let _ = ui.button("test.rs");
                });
                egui::CentralPanel::default().show(ui, |ui| {
                    show_editor_view(
                        ui,
                        tab,
                        find_bar,
                        14.0,
                        false,
                        None,
                        focus_id,
                        request_focus,
                    );
                });
            });
            let ime_enabled = out.platform_output.ime.is_some();
            out.textures_delta.clear();
            let focused = ctx.memory(|m| m.has_focus(focus_id));
            (focused, ime_enabled)
        };

        // Frame 1: initial layout
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            false,
        );
        assert!(!focused);

        // Frame 2: pointer down inside editor canvas -> immediately gains focus & enables IME
        let (focused, ime_enabled) = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(150.0, 150.0)),
                    Event::PointerButton {
                        pos: Pos2::new(150.0, 150.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "editor should focus on pointer down");
        assert!(ime_enabled, "editor should expose IMEOutput while focused");

        // Frame 3: pointer release -> focus MUST persist (not cleared by dead-man's-switch)
        let (focused, ime_enabled) = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(150.0, 150.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "editor must retain focus on pointer release");
        assert!(ime_enabled);

        // Frame 4: idle repaint frame -> focus MUST persist
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            false,
        );
        assert!(focused, "editor must retain focus across idle repaints");

        // Frame 5: type ASCII + Enter + Tab + Chinese IME commit
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::Text("hello_yare".to_string()),
                    Event::Key {
                        key: Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::Tab,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Ime(ImeEvent::Commit("你好".to_string())),
                ],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "editor must keep focus during typing and Tab");
        assert!(tab.dirty, "editor tab should be marked dirty after typing");
        let content = tab.editor.document().unwrap().text_utf8();
        assert!(
            content.contains("hello_yare") && content.contains('\n') && content.contains("你好"),
            "unexpected SweetEditor content: {content:?}"
        );

        // Frame 6: Escape and Arrow keys must NOT release focus
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::Key {
                        key: Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::ArrowLeft,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            false,
        );
        assert!(focused, "Escape/Arrows must keep editor focused");

        // Frame 7: clicking outside (top strip) without request_focus surrenders focus
        let _ = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(20.0, 10.0)),
                    Event::PointerButton {
                        pos: Pos2::new(20.0, 10.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            false,
        );
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(20.0, 10.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            false,
        );
        assert!(!focused, "clicking outside should surrender editor focus");

        // Frame 8: clicking top tab bar with request_focus=true must NOT immediately surrender focus
        let _ = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(20.0, 10.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            false,
        );
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerButton {
                    pos: Pos2::new(20.0, 10.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            true,
        );
        assert!(
            focused,
            "programmatic focus on tab switch must survive same-frame click outside"
        );
        let (focused, _) = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            false,
        );
        assert!(focused, "programmatic focus must persist into next frame");
    }

    #[test]
    fn editor_view_scrolls_smoothly_on_line_unit_mouse_wheel() {
        let ctx = egui::Context::default();
        let focus_id = Id::unique("test_wheel_editor_canvas");
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 300.0));
        let long_doc: String = (0..150)
            .map(|i| format!("line {i:03}: let value_{i} = {i} * 2;\n"))
            .collect();
        let mut tab = make_test_tab(&ctx, &long_doc);
        let mut find_bar = FindBarState::default();

        let run_frame = |tab: &mut EditorTab,
                         find_bar: &mut FindBarState,
                         raw_input: egui::RawInput|
         -> i32 {
            let mut out = ctx.run_ui(raw_input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show_editor_view(ui, tab, find_bar, 14.0, false, None, focus_id, false);
                });
            });
            out.textures_delta.clear();
            tab.render_model
                .as_ref()
                .and_then(|m| m.lines.first())
                .map(|l| l.logical_line)
                .unwrap_or(0)
        };

        // Frame 1: initial layout at top
        let first_line = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![Event::PointerMoved(Pos2::new(200.0, 150.0))],
                ..Default::default()
            },
        );
        assert_eq!(first_line, 0);

        // Frame 2: standard mouse wheel notch down (MouseWheelUnit::Line, delta.y = -3.0)
        let scrolled_line = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(200.0, 150.0)),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, -3.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        assert!(
            scrolled_line >= 3,
            "mouse wheel down (Line -3.0) should scroll down several lines, got first visible line {scrolled_line}"
        );

        // Frame 3: mouse wheel back up returns to line 0
        let back_top = run_frame(
            &mut tab,
            &mut find_bar,
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    Event::PointerMoved(Pos2::new(200.0, 150.0)),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, 10.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
        );
        assert_eq!(back_top, 0, "scrolling back up should reach top of file");
    }
}
