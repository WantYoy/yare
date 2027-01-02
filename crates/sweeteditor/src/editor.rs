use std::ffi::{CStr, CString};

use sweeteditor_sys as sys;

use crate::document::Document;
use crate::measurer::{TextMeasurer, raw_measurer_vtable, with_measurer};
use crate::protocol::{
    self, ProtocolError, decode_action_result, decode_layout_metrics, decode_render_model,
    decode_scroll_metrics, decode_search_state,
};
use crate::types::*;

/// Owned handle to a SweetEditor `EditorCore` instance.
pub struct Editor {
    handle: isize,
    // Keep the currently attached document alive for at least as long as the editor uses it.
    _document: Option<Document>,
}

struct OwnedBinaryPayload {
    ptr: *const u8,
    size: usize,
}

impl OwnedBinaryPayload {
    fn new(ptr: *const u8, size: usize) -> Result<Self, ProtocolError> {
        if ptr.is_null() || size == 0 {
            if !ptr.is_null() {
                unsafe { sys::free_binary_data(ptr as isize) };
            }
            return Err(ProtocolError::NullPayload);
        }
        Ok(Self { ptr, size })
    }

    fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.size) }
    }
}

impl Drop for OwnedBinaryPayload {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { sys::free_binary_data(self.ptr as isize) };
            self.ptr = std::ptr::null();
        }
    }
}

fn cstring_sanitized(text: &str) -> CString {
    match CString::new(text) {
        Ok(s) => s,
        Err(_) => CString::new(text.replace('\0', "\u{FFFD}")).unwrap(),
    }
}

impl Editor {
    pub fn new(options: &EditorOptions, measurer: &mut dyn TextMeasurer) -> Self {
        let encoded = protocol::encode_editor_options(options);
        let handle = with_measurer(measurer, || unsafe {
            sys::create_editor(raw_measurer_vtable(), encoded.as_ptr(), encoded.len())
        });
        assert!(handle != 0, "create_editor returned null handle");
        Self {
            handle,
            _document: None,
        }
    }

    fn call_action(
        &self,
        measurer: &mut dyn TextMeasurer,
        f: impl FnOnce(*mut usize) -> *const u8,
    ) -> Result<EditorActionResult, ProtocolError> {
        let mut out_size = 0usize;
        let ptr = with_measurer(measurer, || f(&mut out_size));
        let payload = OwnedBinaryPayload::new(ptr, out_size)?;
        decode_action_result(payload.as_slice())
    }

    fn call_action_no_measure(
        &self,
        f: impl FnOnce(*mut usize) -> *const u8,
    ) -> Result<EditorActionResult, ProtocolError> {
        let mut out_size = 0usize;
        let ptr = f(&mut out_size);
        let payload = OwnedBinaryPayload::new(ptr, out_size)?;
        decode_action_result(payload.as_slice())
    }

    pub fn set_document(
        &mut self,
        doc: Document,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let doc_handle = doc.handle();
        let res = self.call_action(measurer, |out_size| unsafe {
            sys::editor_set_document(self.handle, doc_handle, out_size)
        });
        self._document = Some(doc);
        res
    }

    pub fn document(&self) -> Option<&Document> {
        self._document.as_ref()
    }

    pub fn set_viewport(
        &mut self,
        width: i32,
        height: i32,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_set_viewport(self.handle, width.max(1), height.max(1), out_size)
        })
    }

    pub fn on_font_metrics_changed(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_on_font_metrics_changed(self.handle, out_size)
        })
    }

    pub fn set_tab_size(
        &mut self,
        tab_size: i32,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_set_tab_size(self.handle, tab_size.max(1), out_size)
        })
    }

    pub fn set_insert_spaces(&mut self, enabled: bool) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_insert_spaces(self.handle, i32::from(enabled), out_size)
        })
    }

    pub fn set_auto_indent_mode(
        &mut self,
        mode: AutoIndentMode,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_auto_indent_mode(self.handle, mode as i32, out_size)
        })
    }

    pub fn set_backspace_unindent(
        &mut self,
        enabled: bool,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_backspace_unindent(self.handle, i32::from(enabled), out_size)
        })
    }

    pub fn set_wrap_mode(
        &mut self,
        mode: WrapMode,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_set_wrap_mode(self.handle, mode as i32, out_size)
        })
    }

    pub fn set_fold_arrow_mode(
        &mut self,
        mode: FoldArrowMode,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_fold_arrow_mode(self.handle, mode as i32, out_size)
        })
    }

    pub fn set_line_spacing(
        &mut self,
        add: f32,
        mult: f32,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_line_spacing(self.handle, add, mult, out_size)
        })
    }

    pub fn set_content_start_padding(
        &mut self,
        padding: f32,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_content_start_padding(self.handle, padding, out_size)
        })
    }

    pub fn set_show_split_line(&mut self, show: bool) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_show_split_line(self.handle, i32::from(show), out_size)
        })
    }

    pub fn set_gutter_sticky(&mut self, sticky: bool) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_gutter_sticky(self.handle, i32::from(sticky), out_size)
        })
    }

    pub fn set_gutter_visible(&mut self, visible: bool) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_gutter_visible(self.handle, i32::from(visible), out_size)
        })
    }

    pub fn set_current_line_render_mode(
        &mut self,
        mode: CurrentLineRenderMode,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_current_line_render_mode(self.handle, mode as i32, out_size)
        })
    }

    pub fn set_handle_config(
        &mut self,
        cfg: &HandleConfig,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_handle_config(cfg);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_handle_config(self.handle, bytes.as_ptr(), bytes.len(), out_size)
        })
    }

    pub fn set_scrollbar_config(
        &mut self,
        cfg: &ScrollbarConfig,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_scrollbar_config(cfg);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_scrollbar_config(self.handle, bytes.as_ptr(), bytes.len(), out_size)
        })
    }

    pub fn set_render_colors(
        &mut self,
        colors: &EditorRenderColors,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_render_colors(colors);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_editor_render_colors(
                self.handle,
                bytes.as_ptr(),
                bytes.len(),
                out_size,
            )
        })
    }

    pub fn set_range_effect_styles(
        &mut self,
        styles: &EditorRangeEffectStyles,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_range_effect_styles(styles);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_editor_range_effect_styles(
                self.handle,
                bytes.as_ptr(),
                bytes.len(),
                out_size,
            )
        })
    }

    pub fn set_scale(
        &mut self,
        scale: f32,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_set_scale(self.handle, scale, out_size)
        })
    }

    pub fn register_batch_text_styles(
        &mut self,
        styles: &[(u32, TextStyle)],
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_register_batch_text_styles(styles);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_register_batch_text_styles(
                self.handle,
                bytes.as_ptr(),
                bytes.len(),
                out_size,
            )
        })
    }

    pub fn set_batch_line_spans(
        &mut self,
        layer: SpanLayer,
        entries: &[(u32, Vec<StyleSpan>)],
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_set_batch_line_spans(layer, entries);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_batch_line_spans(self.handle, bytes.as_ptr(), bytes.len(), out_size)
        })
    }

    pub fn clear_highlights_layer(
        &mut self,
        layer: SpanLayer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_clear_highlights_layer(self.handle, layer as u8, out_size)
        })
    }

    pub fn set_batch_line_diagnostics(
        &mut self,
        entries: &[(u32, Vec<DiagnosticSpan>)],
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_set_batch_line_diagnostics(entries);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_batch_line_diagnostics(
                self.handle,
                bytes.as_ptr(),
                bytes.len(),
                out_size,
            )
        })
    }

    pub fn clear_diagnostics(&mut self) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_clear_diagnostics(self.handle, out_size)
        })
    }

    pub fn set_batch_line_inlay_hints(
        &mut self,
        entries: &[(u32, Vec<InlayHint>)],
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_set_batch_line_inlay_hints(entries);
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_set_batch_line_inlay_hints(
                self.handle,
                bytes.as_ptr(),
                bytes.len(),
                out_size,
            )
        })
    }

    pub fn clear_inlay_hints(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_clear_inlay_hints(self.handle, out_size)
        })
    }

    pub fn set_batch_line_document_highlights(
        &mut self,
        entries: &[(u32, Vec<DocumentHighlight>)],
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_set_batch_line_document_highlights(entries);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_batch_line_document_highlights(
                self.handle,
                bytes.as_ptr(),
                bytes.len(),
                out_size,
            )
        })
    }

    pub fn clear_document_highlights(&mut self) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_clear_document_highlights(self.handle, out_size)
        })
    }

    pub fn set_batch_line_links(
        &mut self,
        entries: &[(u32, Vec<LinkSpan>)],
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_set_batch_line_links(entries);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_batch_line_links(self.handle, bytes.as_ptr(), bytes.len(), out_size)
        })
    }

    pub fn clear_links(&mut self) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_clear_links(self.handle, out_size)
        })
    }

    pub fn link_target_at(&self, line: usize, column: usize) -> Option<String> {
        unsafe {
            let ptr = sys::editor_get_link_target_at(self.handle, line, column);
            if ptr.is_null() {
                return None;
            }
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            sys::free_u8_string(ptr as isize);
            if s.is_empty() { None } else { Some(s) }
        }
    }

    pub fn set_batch_line_codelens(
        &mut self,
        entries: &[(u32, Vec<CodeLensItem>)],
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_set_batch_line_codelens(entries);
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_set_batch_line_codelens(self.handle, bytes.as_ptr(), bytes.len(), out_size)
        })
    }

    pub fn clear_codelens(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_clear_codelens(self.handle, out_size)
        })
    }

    pub fn set_fold_regions(
        &mut self,
        regions: &[FoldRegion],
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_fold_regions(regions);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_fold_regions(self.handle, bytes.as_ptr(), bytes.len(), out_size)
        })
    }

    pub fn toggle_fold(&mut self, line: usize) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_toggle_fold(self.handle, line, out_size)
        })
    }

    pub fn fold_at(&mut self, line: usize) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_fold_at(self.handle, line, out_size)
        })
    }

    pub fn unfold_at(&mut self, line: usize) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_unfold_at(self.handle, line, out_size)
        })
    }

    pub fn fold_all(&mut self) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_fold_all(self.handle, out_size)
        })
    }

    pub fn unfold_all(&mut self) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_unfold_all(self.handle, out_size)
        })
    }

    pub fn is_line_visible(&self, line: usize) -> bool {
        unsafe { sys::editor_is_line_visible(self.handle, line) != 0 }
    }

    pub fn visible_line_range(&self) -> Option<(u32, u32)> {
        let mut start = -1i32;
        let mut end = -1i32;
        unsafe {
            sys::editor_get_visible_line_range(self.handle, &mut start, &mut end);
        }
        if start >= 0 && end >= start {
            Some((start as u32, end as u32))
        } else {
            None
        }
    }

    pub fn set_indent_guides(
        &mut self,
        guides: &[IndentGuide],
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_indent_guides(guides);
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_indent_guides(self.handle, bytes.as_ptr(), bytes.len(), out_size)
        })
    }

    pub fn clear_guides(&mut self) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_clear_guides(self.handle, out_size)
        })
    }

    pub fn set_bracket_pairs(
        &mut self,
        pairs: &[(char, char)],
    ) -> Result<EditorActionResult, ProtocolError> {
        let open: Vec<u32> = pairs.iter().map(|&(o, _)| o as u32).collect();
        let close: Vec<u32> = pairs.iter().map(|&(_, c)| c as u32).collect();
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_bracket_pairs(
                self.handle,
                open.as_ptr(),
                close.as_ptr(),
                pairs.len(),
                out_size,
            )
        })
    }

    pub fn set_auto_closing_pairs(
        &mut self,
        pairs: &[(char, char)],
    ) -> Result<EditorActionResult, ProtocolError> {
        let open: Vec<u32> = pairs.iter().map(|&(o, _)| o as u32).collect();
        let close: Vec<u32> = pairs.iter().map(|&(_, c)| c as u32).collect();
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_set_auto_closing_pairs(
                self.handle,
                open.as_ptr(),
                close.as_ptr(),
                pairs.len(),
                out_size,
            )
        })
    }

    pub fn handle_gesture_event(
        &mut self,
        event: &GestureEvent,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_gesture_event(event);
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_handle_gesture_event(self.handle, bytes.as_ptr(), bytes.len(), out_size)
        })
    }

    pub fn handle_key_event(
        &mut self,
        key_code: KeyCode,
        text: Option<&str>,
        modifiers: u8,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let ctext = text.map(cstring_sanitized);
        let text_ptr = ctext.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_handle_key_event(self.handle, key_code as u16, text_ptr, modifiers, out_size)
        })
    }

    pub fn tick_animations(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_tick_animations(self.handle, out_size)
        })
    }

    pub fn insert_text(
        &mut self,
        text: &str,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let ctext = cstring_sanitized(text);
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_insert_text(self.handle, ctext.as_ptr(), out_size)
        })
    }

    pub fn replace_text(
        &mut self,
        start_line: usize,
        start_column: usize,
        end_line: usize,
        end_column: usize,
        text: &str,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let ctext = cstring_sanitized(text);
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_replace_text(
                self.handle,
                start_line,
                start_column,
                end_line,
                end_column,
                ctext.as_ptr(),
                out_size,
            )
        })
    }

    pub fn backspace(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_backspace(self.handle, out_size)
        })
    }

    pub fn delete_forward(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_delete_forward(self.handle, out_size)
        })
    }

    pub fn undo(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_undo(self.handle, out_size)
        })
    }

    pub fn redo(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_redo(self.handle, out_size)
        })
    }

    pub fn can_undo(&self) -> bool {
        unsafe { sys::editor_can_undo(self.handle) != 0 }
    }

    pub fn can_redo(&self) -> bool {
        unsafe { sys::editor_can_redo(self.handle) != 0 }
    }

    pub fn select_all(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_select_all(self.handle, out_size)
        })
    }

    pub fn set_selection(
        &mut self,
        start_line: usize,
        start_column: usize,
        end_line: usize,
        end_column: usize,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_set_selection(
                self.handle,
                start_line,
                start_column,
                end_line,
                end_column,
                out_size,
            )
        })
    }

    pub fn insert_snippet(
        &mut self,
        snippet_template: &str,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let ctext = cstring_sanitized(snippet_template);
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_insert_snippet(self.handle, ctext.as_ptr(), out_size)
        })
    }

    pub fn is_in_linked_editing(&self) -> bool {
        unsafe { sys::editor_is_in_linked_editing(self.handle) != 0 }
    }

    pub fn linked_editing_next(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_linked_editing_next(self.handle, out_size)
        })
    }

    pub fn linked_editing_prev(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_linked_editing_prev(self.handle, out_size)
        })
    }

    pub fn cancel_linked_editing(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_cancel_linked_editing(self.handle, out_size)
        })
    }

    pub fn selected_text(&self) -> String {
        unsafe {
            let ptr = sys::editor_get_selected_text(self.handle);
            if ptr.is_null() {
                return String::new();
            }
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            sys::free_u8_string(ptr as isize);
            s
        }
    }

    pub fn selection_range(&self) -> Option<TextRange> {
        let mut sl = 0usize;
        let mut sc = 0usize;
        let mut el = 0usize;
        let mut ec = 0usize;
        let has = unsafe {
            sys::editor_get_selection(self.handle, &mut sl, &mut sc, &mut el, &mut ec)
        };
        if has != 0 {
            Some(TextRange {
                start: TextPosition {
                    line: sl as i32,
                    column: sc as i32,
                },
                end: TextPosition {
                    line: el as i32,
                    column: ec as i32,
                },
            })
        } else {
            None
        }
    }

    pub fn cursor_position(&self) -> TextPosition {
        let mut line = 0usize;
        let mut col = 0usize;
        unsafe { sys::editor_get_cursor_position(self.handle, &mut line, &mut col) };
        TextPosition {
            line: line as i32,
            column: col as i32,
        }
    }

    pub fn cursor_rect(&self) -> (f32, f32, f32) {
        let (mut x, mut y, mut h) = (0.0, 0.0, 0.0);
        unsafe { sys::editor_get_cursor_rect(self.handle, &mut x, &mut y, &mut h) };
        (x, y, h)
    }

    pub fn position_rect(&self, line: usize, column: usize) -> (f32, f32, f32) {
        let (mut x, mut y, mut h) = (0.0, 0.0, 0.0);
        unsafe {
            sys::editor_get_position_rect(self.handle, line, column, &mut x, &mut y, &mut h)
        };
        (x, y, h)
    }

    pub fn goto_position(
        &mut self,
        line: usize,
        column: usize,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_goto_position(self.handle, line, column, out_size)
        })
    }

    pub fn set_scroll(
        &mut self,
        scroll_x: f32,
        scroll_y: f32,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_set_scroll(self.handle, scroll_x, scroll_y, out_size)
        })
    }

    pub fn search(
        &mut self,
        pattern: &str,
        options: &SearchOptions,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_search_request(pattern, options);
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_search(self.handle, bytes.as_ptr(), bytes.len(), out_size)
        })
    }

    pub fn find_next_search_match(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_find_next_search_match(self.handle, out_size)
        })
    }

    pub fn find_previous_search_match(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_find_previous_search_match(self.handle, out_size)
        })
    }

    pub fn replace_current_search_match(
        &mut self,
        replacement: &str,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_u8_string(replacement);
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_replace_current_search_match(
                self.handle,
                bytes.as_ptr(),
                bytes.len(),
                out_size,
            )
        })
    }

    pub fn replace_all_search_matches(
        &mut self,
        replacement: &str,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorActionResult, ProtocolError> {
        let bytes = protocol::encode_u8_string(replacement);
        self.call_action(measurer, |out_size| unsafe {
            sys::editor_replace_all_search_matches(
                self.handle,
                bytes.as_ptr(),
                bytes.len(),
                out_size,
            )
        })
    }

    pub fn clear_search(&mut self) -> Result<EditorActionResult, ProtocolError> {
        self.call_action_no_measure(|out_size| unsafe {
            sys::editor_clear_search(self.handle, out_size)
        })
    }

    pub fn search_state(&self) -> Result<SearchState, ProtocolError> {
        let mut out_size = 0usize;
        let ptr = unsafe { sys::editor_get_search_state(self.handle, &mut out_size) };
        let payload = OwnedBinaryPayload::new(ptr, out_size)?;
        decode_search_state(payload.as_slice())
    }

    pub fn build_render_model(
        &mut self,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<EditorRenderModel, ProtocolError> {
        let mut out_size = 0usize;
        let ptr = with_measurer(measurer, || unsafe {
            sys::editor_build_render_model(self.handle, &mut out_size)
        });
        let payload = OwnedBinaryPayload::new(ptr, out_size)?;
        decode_render_model(payload.as_slice())
    }

    pub fn layout_metrics(&self) -> Result<LayoutMetrics, ProtocolError> {
        let mut out_size = 0usize;
        let ptr = unsafe { sys::editor_get_layout_metrics(self.handle, &mut out_size) };
        let payload = OwnedBinaryPayload::new(ptr, out_size)?;
        decode_layout_metrics(payload.as_slice())
    }

    pub fn scroll_metrics(&self) -> Result<ScrollMetrics, ProtocolError> {
        let mut out_size = 0usize;
        let ptr = unsafe { sys::editor_get_scroll_metrics(self.handle, &mut out_size) };
        let payload = OwnedBinaryPayload::new(ptr, out_size)?;
        decode_scroll_metrics(payload.as_slice())
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe { sys::free_editor(self.handle) };
            self.handle = 0;
        }
    }
}
