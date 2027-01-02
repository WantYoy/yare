use thiserror::Error;

use crate::types::*;

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("unexpected EOF reading CoreProtocol payload (needed {needed} bytes, remaining {remaining})")]
    UnexpectedEof { needed: usize, remaining: usize },
    #[error("invalid UTF-8 string in CoreProtocol payload: {0}")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),
    #[error("null binary payload returned from SweetEditor core")]
    NullPayload,
    #[error("trailing unread bytes in CoreProtocol payload: {0}")]
    TrailingBytes(usize),
}

pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_bool_i32(&mut self, v: bool) {
        self.write_i32(if v { 1 } else { 0 });
    }

    pub fn write_bool_u8(&mut self, v: bool) {
        self.write_u8(if v { 1 } else { 0 });
    }

    pub fn write_utf8(&mut self, s: &str) {
        self.write_u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
    }

    pub fn write_point(&mut self, p: PointF) {
        self.write_f32(p.x);
        self.write_f32(p.y);
    }

    pub fn write_text_style(&mut self, s: TextStyle) {
        self.write_i32(s.color);
        self.write_i32(s.background_color);
        self.write_i32(s.font_style);
    }

    pub fn write_range_effect_style(&mut self, s: RangeEffectStyle) {
        self.write_i32(s.foreground_color);
        self.write_i32(s.background_color);
        self.write_i32(s.border_color);
        self.write_i32(s.underline_color);
        self.write_i32(s.underline_style);
    }
}

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn finish(self) -> Result<(), ProtocolError> {
        let rem = self.remaining();
        if rem != 0 {
            return Err(ProtocolError::TrailingBytes(rem));
        }
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], ProtocolError> {
        let rem = self.remaining();
        if rem < n {
            return Err(ProtocolError::UnexpectedEof {
                needed: n,
                remaining: rem,
            });
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    pub fn read_u32(&mut self) -> Result<u32, ProtocolError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn read_i32(&mut self) -> Result<i32, ProtocolError> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn read_u64(&mut self) -> Result<u64, ProtocolError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn read_i64(&mut self) -> Result<i64, ProtocolError> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn read_f32(&mut self) -> Result<f32, ProtocolError> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn read_bool_i32(&mut self) -> Result<bool, ProtocolError> {
        Ok(self.read_i32()? != 0)
    }

    pub fn read_utf8(&mut self) -> Result<String, ProtocolError> {
        let len = self.read_u32()? as usize;
        let bytes = self.take(len)?;
        Ok(String::from_utf8(bytes.to_vec())?)
    }

    pub fn read_point(&mut self) -> Result<PointF, ProtocolError> {
        Ok(PointF {
            x: self.read_f32()?,
            y: self.read_f32()?,
        })
    }

    pub fn read_size(&mut self) -> Result<SizeF, ProtocolError> {
        Ok(SizeF {
            width: self.read_f32()?,
            height: self.read_f32()?,
        })
    }

    pub fn read_rect(&mut self) -> Result<RectF, ProtocolError> {
        Ok(RectF {
            origin: self.read_point()?,
            width: self.read_f32()?,
            height: self.read_f32()?,
        })
    }

    pub fn read_text_position(&mut self) -> Result<TextPosition, ProtocolError> {
        Ok(TextPosition {
            line: self.read_i32()?,
            column: self.read_i32()?,
        })
    }

    pub fn read_text_range(&mut self) -> Result<TextRange, ProtocolError> {
        Ok(TextRange {
            start: self.read_text_position()?,
            end: self.read_text_position()?,
        })
    }

    pub fn read_text_style(&mut self) -> Result<TextStyle, ProtocolError> {
        Ok(TextStyle {
            color: self.read_i32()?,
            background_color: self.read_i32()?,
            font_style: self.read_i32()?,
        })
    }

    pub fn read_range_effect_style(&mut self) -> Result<RangeEffectStyle, ProtocolError> {
        Ok(RangeEffectStyle {
            foreground_color: self.read_i32()?,
            background_color: self.read_i32()?,
            border_color: self.read_i32()?,
            underline_color: self.read_i32()?,
            underline_style: self.read_i32()?,
        })
    }

    fn read_list<T>(
        &mut self,
        mut item_fn: impl FnMut(&mut Self) -> Result<T, ProtocolError>,
    ) -> Result<Vec<T>, ProtocolError> {
        let count = self.read_u32()? as usize;
        let mut out = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            out.push(item_fn(self)?);
        }
        Ok(out)
    }
}

// --- Encoders ---

pub fn encode_editor_options(opts: &EditorOptions) -> Vec<u8> {
    let mut w = Writer::with_capacity(64);
    w.write_f32(opts.touch_slop);
    w.write_i64(opts.double_tap_timeout);
    w.write_i64(opts.long_press_ms);
    w.write_f32(opts.fling_friction);
    w.write_f32(opts.fling_min_velocity);
    w.write_f32(opts.fling_max_velocity);
    w.write_u64(opts.max_undo_stack_size);
    w.write_i64(opts.key_chord_timeout_ms);
    w.write_bool_u8(opts.reveal_selection_end_on_select_all);
    w.into_bytes()
}

pub fn encode_gesture_event(ev: &GestureEvent) -> Vec<u8> {
    let mut w = Writer::with_capacity(40 + ev.points.len() * 8);
    w.write_i32(ev.event_type as i32);
    w.write_u32(ev.points.len() as u32);
    for p in &ev.points {
        w.write_point(*p);
    }
    w.write_i32(ev.modifiers as i32);
    w.write_f32(ev.wheel_delta_x);
    w.write_f32(ev.wheel_delta_y);
    w.write_f32(ev.direct_scale);
    w.into_bytes()
}

pub fn encode_handle_config(cfg: &HandleConfig) -> Vec<u8> {
    let mut w = Writer::with_capacity(32);
    w.write_f32(cfg.start_hit_area.left);
    w.write_f32(cfg.start_hit_area.top);
    w.write_f32(cfg.start_hit_area.right);
    w.write_f32(cfg.start_hit_area.bottom);
    w.write_f32(cfg.end_hit_area.left);
    w.write_f32(cfg.end_hit_area.top);
    w.write_f32(cfg.end_hit_area.right);
    w.write_f32(cfg.end_hit_area.bottom);
    w.into_bytes()
}

pub fn encode_scrollbar_config(cfg: &ScrollbarConfig) -> Vec<u8> {
    let mut w = Writer::with_capacity(32);
    w.write_f32(cfg.thickness);
    w.write_f32(cfg.min_thumb);
    w.write_f32(cfg.thumb_hit_padding);
    w.write_i32(cfg.mode as i32);
    w.write_bool_u8(cfg.thumb_draggable);
    w.write_i32(cfg.track_tap_mode as i32);
    w.write_u16(cfg.fade_delay_ms);
    w.write_u16(cfg.fade_duration_ms);
    w.into_bytes()
}

pub fn encode_render_colors(colors: &EditorRenderColors) -> Vec<u8> {
    let mut w = Writer::with_capacity(36);
    w.write_i32(colors.text_foreground);
    w.write_i32(colors.link_foreground);
    w.write_i32(colors.active_link_foreground);
    w.write_i32(colors.codelens_foreground);
    w.write_i32(colors.active_codelens_foreground);
    w.write_i32(colors.diff_added_line_background);
    w.write_i32(colors.diff_removed_line_background);
    w.write_i32(colors.diff_added_gutter_background);
    w.write_i32(colors.diff_removed_gutter_background);
    w.into_bytes()
}

pub fn encode_range_effect_styles(styles: &EditorRangeEffectStyles) -> Vec<u8> {
    let mut w = Writer::with_capacity(14 * 20);
    w.write_range_effect_style(styles.selection);
    w.write_range_effect_style(styles.search_match);
    w.write_range_effect_style(styles.search_current);
    w.write_range_effect_style(styles.document_highlight_text);
    w.write_range_effect_style(styles.document_highlight_read);
    w.write_range_effect_style(styles.document_highlight_write);
    w.write_range_effect_style(styles.linked_editing_active);
    w.write_range_effect_style(styles.linked_editing_inactive);
    w.write_range_effect_style(styles.ime_composition);
    w.write_range_effect_style(styles.bracket_match);
    w.write_range_effect_style(styles.diagnostic_error);
    w.write_range_effect_style(styles.diagnostic_warning);
    w.write_range_effect_style(styles.diagnostic_info);
    w.write_range_effect_style(styles.diagnostic_hint);
    w.into_bytes()
}

pub fn encode_register_batch_text_styles(styles: &[(u32, TextStyle)]) -> Vec<u8> {
    let mut w = Writer::with_capacity(4 + styles.len() * 16);
    w.write_u32(styles.len() as u32);
    for &(style_id, style) in styles {
        w.write_u32(style_id);
        w.write_text_style(style);
    }
    w.into_bytes()
}

pub fn encode_set_batch_line_diagnostics(entries: &[(u32, Vec<DiagnosticSpan>)]) -> Vec<u8> {
    let mut w = Writer::with_capacity(4 + entries.len() * 24);
    w.write_u32(entries.len() as u32);
    for (line, diags) in entries {
        w.write_u32(*line);
        w.write_u32(diags.len() as u32);
        for d in diags {
            w.write_u32(d.column);
            w.write_u32(d.length);
            w.write_i32(d.severity as i32);
        }
    }
    w.into_bytes()
}

pub fn encode_set_batch_line_spans(layer: SpanLayer, entries: &[(u32, Vec<StyleSpan>)]) -> Vec<u8> {
    let mut w = Writer::with_capacity(8 + entries.len() * 32);
    w.write_i32(layer as i32);
    w.write_u32(entries.len() as u32);
    for (line, spans) in entries {
        w.write_u32(*line);
        w.write_u32(spans.len() as u32);
        for span in spans {
            w.write_u32(span.column);
            w.write_u32(span.length);
            w.write_u32(span.style_id);
        }
    }
    w.into_bytes()
}

pub fn encode_set_batch_line_inlay_hints(entries: &[(u32, Vec<InlayHint>)]) -> Vec<u8> {
    let mut w = Writer::with_capacity(4 + entries.len() * 32);
    w.write_u32(entries.len() as u32);
    for (line, hints) in entries {
        w.write_u32(*line);
        w.write_u32(hints.len() as u32);
        for h in hints {
            w.write_i32(h.inlay_type as i32);
            w.write_u32(h.column);
            w.write_i32(h.int_value);
            w.write_utf8(&h.text);
        }
    }
    w.into_bytes()
}

pub fn encode_set_batch_line_document_highlights(
    entries: &[(u32, Vec<DocumentHighlight>)],
) -> Vec<u8> {
    let mut w = Writer::with_capacity(4 + entries.len() * 24);
    w.write_u32(entries.len() as u32);
    for (line, highlights) in entries {
        w.write_u32(*line);
        w.write_u32(highlights.len() as u32);
        for h in highlights {
            w.write_u32(h.column);
            w.write_u32(h.length);
            w.write_i32(h.kind as i32);
        }
    }
    w.into_bytes()
}

pub fn encode_set_batch_line_links(entries: &[(u32, Vec<LinkSpan>)]) -> Vec<u8> {
    let mut w = Writer::with_capacity(4 + entries.len() * 32);
    w.write_u32(entries.len() as u32);
    for (line, links) in entries {
        w.write_u32(*line);
        w.write_u32(links.len() as u32);
        for l in links {
            w.write_u32(l.column);
            w.write_u32(l.length);
            w.write_utf8(&l.target);
        }
    }
    w.into_bytes()
}

pub fn encode_set_batch_line_codelens(entries: &[(u32, Vec<CodeLensItem>)]) -> Vec<u8> {
    let mut w = Writer::with_capacity(4 + entries.len() * 32);
    w.write_u32(entries.len() as u32);
    for (line, items) in entries {
        w.write_u32(*line);
        w.write_u32(items.len() as u32);
        for item in items {
            w.write_i32(item.column);
            w.write_i32(item.command_id);
            w.write_utf8(&item.text);
        }
    }
    w.into_bytes()
}

pub fn encode_search_request(pattern: &str, opts: &SearchOptions) -> Vec<u8> {
    let mut w = Writer::with_capacity(24 + pattern.len());
    w.write_utf8(pattern);
    w.write_bool_i32(opts.case_sensitive);
    w.write_bool_i32(opts.whole_word);
    w.write_bool_i32(opts.use_regex);
    w.write_bool_i32(opts.wrap_around);
    w.write_u32(opts.max_matches);
    w.into_bytes()
}

pub fn encode_u8_string(text: &str) -> Vec<u8> {
    let mut w = Writer::with_capacity(4 + text.len());
    w.write_utf8(text);
    w.into_bytes()
}

pub fn encode_fold_regions(regions: &[FoldRegion]) -> Vec<u8> {
    let mut w = Writer::with_capacity(4 + regions.len() * 21);
    w.write_u32(regions.len() as u32);
    for r in regions {
        w.write_u32(r.start_line);
        w.write_u32(r.end_line);
        w.write_bool_u8(r.collapsed);
        let start_col = r
            .start_column
            .map(|c| c.min(i32::MAX as u32) as i32)
            .unwrap_or(FOLD_COLUMN_UNSET);
        let end_col = r
            .end_column
            .map(|c| c.min(i32::MAX as u32) as i32)
            .unwrap_or(FOLD_COLUMN_UNSET);
        w.write_i32(start_col);
        w.write_i32(end_col);
        w.write_utf8(r.collapsed_text.as_deref().unwrap_or(""));
    }
    w.into_bytes()
}

pub fn encode_indent_guides(guides: &[IndentGuide]) -> Vec<u8> {
    let mut w = Writer::with_capacity(4 + guides.len() * 16);
    w.write_u32(guides.len() as u32);
    for g in guides {
        w.write_i32(g.start.line);
        w.write_i32(g.start.column);
        w.write_i32(g.end.line);
        w.write_i32(g.end.column);
    }
    w.into_bytes()
}

// --- Decoders ---

fn skip_ime_state(r: &mut Reader<'_>) -> Result<(), ProtocolError> {
    let _result_code = r.read_i32()?;
    let _session_id = r.read_u64()?;
    let _state_revision = r.read_u64()?;
    // ImeSelection: coord_space (i32), anchor (i64), active (i64), affinity (i32)
    let _sel_coord = r.read_i32()?;
    let _sel_anchor = r.read_i64()?;
    let _sel_active = r.read_i64()?;
    let _sel_affinity = r.read_i32()?;
    // ImeOffsetRange: coord_space (i32), start (i64), end (i64)
    let _comp_coord = r.read_i32()?;
    let _comp_start = r.read_i64()?;
    let _comp_end = r.read_i64()?;
    Ok(())
}

pub fn decode_action_result(data: &[u8]) -> Result<EditorActionResult, ProtocolError> {
    let mut r = Reader::new(data);
    let handled = r.read_bool_i32()?;
    let needs_redraw = r.read_bool_i32()?;
    let source = r.read_i32()?;
    let text_change_kind = r.read_i32()?;
    let cursor_changed = r.read_bool_i32()?;
    let selection_changed = r.read_bool_i32()?;
    let scroll_changed = r.read_bool_i32()?;
    let scale_changed = r.read_bool_i32()?;
    let pointer_cursor_changed = r.read_bool_i32()?;
    let composition_changed = r.read_bool_i32()?;
    let decoration_changed = r.read_bool_i32()?;
    let animation_flags = r.read_u32()?;
    let next_animation_delay_ms = r.read_u32()?;
    let interaction_flags = r.read_u32()?;
    let text_changes = r.read_list(|r| {
        Ok(TextChange {
            range: r.read_text_range()?,
            new_text: r.read_utf8()?,
        })
    })?;
    let cursor_before = r.read_text_position()?;
    let cursor_after = r.read_text_position()?;
    let has_selection_before = r.read_bool_i32()?;
    let has_selection_after = r.read_bool_i32()?;
    let selection_before = r.read_text_range()?;
    let selection_after = r.read_text_range()?;
    let scroll_x_before = r.read_f32()?;
    let scroll_y_before = r.read_f32()?;
    let scroll_x_after = r.read_f32()?;
    let scroll_y_after = r.read_f32()?;
    let scale_before = r.read_f32()?;
    let scale_after = r.read_f32()?;
    let pointer_cursor_before = PointerCursorType::from_i32(r.read_i32()?);
    let pointer_cursor_after = PointerCursorType::from_i32(r.read_i32()?);
    let ime_host_action = r.read_i32()?;
    skip_ime_state(&mut r)?;
    let gesture_type = r.read_i32()?;
    let gesture_event_type = r.read_i32()?;
    let tap_point = r.read_point()?;
    let hit_target = HitTarget {
        target_type: r.read_i32()?,
        line: r.read_i32()?,
        column: r.read_i32()?,
        icon_id: r.read_i32()?,
        color_value: r.read_i32()?,
    };
    let modifiers = r.read_i32()?;
    let command = r.read_i32()?;
    r.finish()?;

    Ok(EditorActionResult {
        handled,
        needs_redraw,
        source,
        text_change_kind,
        cursor_changed,
        selection_changed,
        scroll_changed,
        scale_changed,
        pointer_cursor_changed,
        composition_changed,
        decoration_changed,
        animation_flags,
        next_animation_delay_ms,
        interaction_flags,
        text_changes,
        cursor_before,
        cursor_after,
        has_selection_before,
        has_selection_after,
        selection_before,
        selection_after,
        scroll_x_before,
        scroll_y_before,
        scroll_x_after,
        scroll_y_after,
        scale_before,
        scale_after,
        pointer_cursor_before,
        pointer_cursor_after,
        ime_host_action,
        gesture_type,
        gesture_event_type,
        tap_point,
        hit_target,
        modifiers,
        command,
    })
}

fn read_scrollbar_model(r: &mut Reader<'_>) -> Result<ScrollbarModel, ProtocolError> {
    Ok(ScrollbarModel {
        visible: r.read_bool_i32()?,
        alpha: r.read_f32()?,
        thumb_active: r.read_bool_i32()?,
        track: r.read_rect()?,
        thumb: r.read_rect()?,
    })
}

fn read_selection_handle(r: &mut Reader<'_>) -> Result<SelectionHandleModel, ProtocolError> {
    Ok(SelectionHandleModel {
        position: r.read_point()?,
        height: r.read_f32()?,
        visible: r.read_bool_i32()?,
    })
}

pub fn decode_render_model(data: &[u8]) -> Result<EditorRenderModel, ProtocolError> {
    let mut r = Reader::new(data);
    let split_x = r.read_f32()?;
    let split_line_visible = r.read_bool_i32()?;
    let scroll_x = r.read_f32()?;
    let scroll_y = r.read_f32()?;
    let viewport_size = r.read_size()?;
    let current_line = r.read_point()?;
    let current_line_render_mode = CurrentLineRenderMode::from_i32(r.read_i32()?);
    let lines = r.read_list(|r| {
        let logical_line = r.read_i32()?;
        let wrap_index = r.read_i32()?;
        let line_number_position = r.read_point()?;
        let runs = r.read_list(|r| {
            Ok(VisualRun {
                run_type: VisualRunType::from_i32(r.read_i32()?),
                x: r.read_f32()?,
                y: r.read_f32()?,
                text: r.read_utf8()?,
                style: r.read_text_style()?,
                icon_id: r.read_i32()?,
                color_value: r.read_i32()?,
                width: r.read_f32()?,
                padding: r.read_f32()?,
                margin: r.read_f32()?,
                active: r.read_bool_i32()?,
            })
        })?;
        let kind = VisualLineKind::from_i32(r.read_i32()?);
        let owns_gutter_semantics = r.read_bool_i32()?;
        let fold_state = FoldState::from_i32(r.read_i32()?);
        let line_number = r.read_i32()?;
        let line_background_color = r.read_i32()?;
        let gutter_background_color = r.read_i32()?;
        Ok(VisualLine {
            logical_line,
            wrap_index,
            line_number_position,
            runs,
            kind,
            owns_gutter_semantics,
            fold_state,
            line_number,
            line_background_color,
            gutter_background_color,
        })
    })?;
    let cursor = CursorModel {
        text_position: r.read_text_position()?,
        position: r.read_point()?,
        height: r.read_f32()?,
        visible: r.read_bool_i32()?,
        show_dragger: r.read_bool_i32()?,
    };
    let range_effects = r.read_list(|r| {
        Ok(RangeEffectRenderItem {
            rect: r.read_rect()?,
            kind: RangeEffectKind::from_i32(r.read_i32()?),
            style: r.read_range_effect_style()?,
        })
    })?;
    let selection_start_handle = read_selection_handle(&mut r)?;
    let selection_end_handle = read_selection_handle(&mut r)?;
    let guide_segments = r.read_list(|r| {
        Ok(GuideSegment {
            direction: r.read_i32()?,
            guide_type: r.read_i32()?,
            style: r.read_i32()?,
            start: r.read_point()?,
            end: r.read_point()?,
            arrow_end: r.read_bool_i32()?,
        })
    })?;
    let max_gutter_icons = r.read_u32()?;
    let gutter_icons = r.read_list(|r| {
        Ok(GutterIconRenderItem {
            logical_line: r.read_i32()?,
            icon_id: r.read_i32()?,
            rect: r.read_rect()?,
        })
    })?;
    let fold_markers = r.read_list(|r| {
        Ok(FoldMarkerRenderItem {
            logical_line: r.read_i32()?,
            fold_state: FoldState::from_i32(r.read_i32()?),
            rect: r.read_rect()?,
        })
    })?;
    let vertical_scrollbar = read_scrollbar_model(&mut r)?;
    let horizontal_scrollbar = read_scrollbar_model(&mut r)?;
    let gutter_sticky = r.read_bool_i32()?;
    let gutter_visible = r.read_bool_i32()?;
    let pointer_cursor_type = PointerCursorType::from_i32(r.read_i32()?);
    r.finish()?;

    Ok(EditorRenderModel {
        split_x,
        split_line_visible,
        scroll_x,
        scroll_y,
        viewport_size,
        current_line,
        current_line_render_mode,
        lines,
        cursor,
        range_effects,
        selection_start_handle,
        selection_end_handle,
        guide_segments,
        max_gutter_icons,
        gutter_icons,
        fold_markers,
        vertical_scrollbar,
        horizontal_scrollbar,
        gutter_sticky,
        gutter_visible,
        pointer_cursor_type,
    })
}

pub fn decode_layout_metrics(data: &[u8]) -> Result<LayoutMetrics, ProtocolError> {
    let mut r = Reader::new(data);
    let m = LayoutMetrics {
        font_height: r.read_f32()?,
        font_ascent: r.read_f32()?,
        line_spacing_add: r.read_f32()?,
        line_spacing_mult: r.read_f32()?,
        line_number_margin: r.read_f32()?,
        line_number_width: r.read_f32()?,
        content_start_padding: r.read_f32()?,
        max_gutter_icons: r.read_u32()?,
        inlay_hint_padding: r.read_f32()?,
        inlay_hint_margin: r.read_f32()?,
        fold_arrow_mode: r.read_i32()?,
        has_fold_regions: r.read_bool_i32()?,
        gutter_sticky: r.read_bool_i32()?,
        gutter_visible: r.read_bool_i32()?,
    };
    r.finish()?;
    Ok(m)
}

pub fn decode_scroll_metrics(data: &[u8]) -> Result<ScrollMetrics, ProtocolError> {
    let mut r = Reader::new(data);
    let m = ScrollMetrics {
        scale: r.read_f32()?,
        scroll_x: r.read_f32()?,
        scroll_y: r.read_f32()?,
        max_scroll_x: r.read_f32()?,
        max_scroll_y: r.read_f32()?,
        content_size: r.read_size()?,
        viewport_size: r.read_size()?,
        text_area_x: r.read_f32()?,
        text_area_width: r.read_f32()?,
        can_scroll_x: r.read_bool_i32()?,
        can_scroll_y: r.read_bool_i32()?,
    };
    r.finish()?;
    Ok(m)
}

pub fn decode_search_state(data: &[u8]) -> Result<SearchState, ProtocolError> {
    let mut r = Reader::new(data);
    let status = SearchStatus::from_i32(r.read_i32()?);
    let pattern = r.read_utf8()?;
    let options = SearchOptions {
        case_sensitive: r.read_bool_i32()?,
        whole_word: r.read_bool_i32()?,
        use_regex: r.read_bool_i32()?,
        wrap_around: r.read_bool_i32()?,
        max_matches: r.read_u32()?,
    };
    let generation = r.read_u64()?;
    let match_count = r.read_u32()?;
    let current_index = r.read_i32()?;
    let has_current_match = r.read_bool_i32()?;
    let current_range = r.read_text_range()?;
    let error_message = r.read_utf8()?;
    r.finish()?;

    Ok(SearchState {
        status,
        pattern,
        options,
        generation,
        match_count,
        current_index,
        has_current_match,
        current_range,
        error_message,
    })
}
