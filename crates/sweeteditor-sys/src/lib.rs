#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int};

pub type U16Char = u16;

/// Mirrors `text_measurer_t` in `include/sweeteditor/c_api.h`.
/// Uses `extern "system"` to match `EDITOR_CALL` (`__stdcall` on Windows, C on Unix).
#[repr(C)]
#[derive(Copy, Clone)]
pub struct text_measurer_t {
    pub measure_text_width: Option<unsafe extern "system" fn(text: *const U16Char, font_style: i32) -> f32>,
    pub measure_inlay_hint_width: Option<unsafe extern "system" fn(text: *const U16Char) -> f32>,
    pub measure_icon_width: Option<unsafe extern "system" fn(icon_id: i32) -> f32>,
    pub get_font_metrics: Option<unsafe extern "system" fn(arr: *mut f32, length: usize)>,
}

unsafe extern "C" {
    // Document lifecycle
    pub fn create_document_from_utf8(text: *const c_char) -> isize;
    pub fn create_document_from_utf16(text: *const U16Char) -> isize;
    pub fn create_document_from_file(path: *const c_char) -> isize;
    pub fn free_document(document_handle: isize);
    pub fn get_document_utf8(document_handle: isize) -> *mut c_char;
    pub fn get_document_utf16(document_handle: isize) -> *mut U16Char;
    pub fn get_document_line_count(document_handle: isize) -> usize;
    pub fn get_document_line_utf8(document_handle: isize, line: usize) -> *mut c_char;
    pub fn get_document_line_utf16(document_handle: isize, line: usize) -> *mut U16Char;

    // Editor lifecycle & configuration
    pub fn create_editor(
        measurer: text_measurer_t,
        options_data: *const u8,
        options_size: usize,
    ) -> isize;
    pub fn free_editor(editor_handle: isize);
    pub fn editor_set_document(
        editor_handle: isize,
        document_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_viewport(
        editor_handle: isize,
        width: i32,
        height: i32,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_on_font_metrics_changed(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_set_fold_arrow_mode(
        editor_handle: isize,
        mode: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_wrap_mode(
        editor_handle: isize,
        mode: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_tab_size(
        editor_handle: isize,
        tab_size: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_scale(
        editor_handle: isize,
        scale: f32,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_line_spacing(
        editor_handle: isize,
        add: f32,
        mult: f32,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_content_start_padding(
        editor_handle: isize,
        padding: f32,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_show_split_line(
        editor_handle: isize,
        show: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_current_line_render_mode(
        editor_handle: isize,
        mode: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_render_whitespace(
        editor_handle: isize,
        mode: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_gutter_sticky(
        editor_handle: isize,
        sticky: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_gutter_visible(
        editor_handle: isize,
        visible: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_handle_config(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_scrollbar_config(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_editor_render_colors(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_editor_range_effect_styles(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;

    // Render model & metrics
    pub fn editor_build_render_model(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_get_layout_metrics(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_get_scroll_metrics(editor_handle: isize, out_size: *mut usize) -> *const u8;

    // Input & events
    pub fn editor_handle_gesture_event(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_update_pointer_modifiers(
        editor_handle: isize,
        modifiers: u8,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_tick_animations(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_handle_key_event(
        editor_handle: isize,
        key_code: u16,
        text: *const c_char,
        modifiers: u8,
        out_size: *mut usize,
    ) -> *const u8;

    // Editing, cursor & selection
    pub fn editor_insert_text(
        editor_handle: isize,
        text: *const c_char,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_replace_text(
        editor_handle: isize,
        start_line: usize,
        start_column: usize,
        end_line: usize,
        end_column: usize,
        text: *const c_char,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_delete_text(
        editor_handle: isize,
        start_line: usize,
        start_column: usize,
        end_line: usize,
        end_column: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_backspace(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_delete_forward(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_undo(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_redo(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_can_undo(editor_handle: isize) -> c_int;
    pub fn editor_can_redo(editor_handle: isize) -> c_int;

    // Search & replace
    pub fn editor_search(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_find_next_search_match(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_find_previous_search_match(
        editor_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_replace_current_search_match(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_replace_all_search_matches(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_clear_search(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_get_search_state(editor_handle: isize, out_size: *mut usize) -> *const u8;

    // Cursor, selection & navigation
    pub fn editor_set_cursor_position(
        editor_handle: isize,
        line: usize,
        column: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_get_cursor_position(
        editor_handle: isize,
        out_line: *mut usize,
        out_column: *mut usize,
    );
    pub fn editor_select_all(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_set_selection(
        editor_handle: isize,
        start_line: usize,
        start_column: usize,
        end_line: usize,
        end_column: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_get_selection(
        editor_handle: isize,
        out_start_line: *mut usize,
        out_start_column: *mut usize,
        out_end_line: *mut usize,
        out_end_column: *mut usize,
    ) -> c_int;
    pub fn editor_get_selected_text(editor_handle: isize) -> *const c_char;
    pub fn editor_set_read_only(
        editor_handle: isize,
        read_only: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_auto_indent_mode(
        editor_handle: isize,
        mode: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_backspace_unindent(
        editor_handle: isize,
        enabled: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_insert_spaces(
        editor_handle: isize,
        enabled: c_int,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_scroll_to_line(
        editor_handle: isize,
        line: usize,
        behavior: u8,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_goto_position(
        editor_handle: isize,
        line: usize,
        column: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_ensure_cursor_visible(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_set_scroll(
        editor_handle: isize,
        scroll_x: f32,
        scroll_y: f32,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_get_cursor_rect(
        editor_handle: isize,
        out_x: *mut f32,
        out_y: *mut f32,
        out_height: *mut f32,
    );
    pub fn editor_get_position_rect(
        editor_handle: isize,
        line: usize,
        column: usize,
        out_x: *mut f32,
        out_y: *mut f32,
        out_height: *mut f32,
    );

    // Styles, diagnostics & decorations
    pub fn editor_register_text_style(
        editor_handle: isize,
        style_id: u32,
        color: i32,
        background_color: i32,
        font_style: i32,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_register_batch_text_styles(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_batch_line_spans(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_clear_highlights_layer(
        editor_handle: isize,
        layer: u8,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_batch_line_diagnostics(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_clear_diagnostics(
        editor_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_batch_line_inlay_hints(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_clear_inlay_hints(
        editor_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_batch_line_document_highlights(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_clear_document_highlights(
        editor_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_batch_line_links(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_clear_links(
        editor_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_get_link_target_at(
        editor_handle: isize,
        line: usize,
        column: usize,
    ) -> *const c_char;
    pub fn editor_set_batch_line_codelens(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_clear_codelens(
        editor_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;

    // Linked editing / VS Code snippets
    pub fn editor_insert_snippet(
        editor_handle: isize,
        snippet_template: *const c_char,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_is_in_linked_editing(editor_handle: isize) -> c_int;
    pub fn editor_linked_editing_next(
        editor_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_linked_editing_prev(
        editor_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_cancel_linked_editing(
        editor_handle: isize,
        out_size: *mut usize,
    ) -> *const u8;

    // Code folding, structural guides & bracket matching
    pub fn editor_set_indent_guides(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_clear_guides(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_set_bracket_pairs(
        editor_handle: isize,
        open_chars: *const u32,
        close_chars: *const u32,
        count: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_auto_closing_pairs(
        editor_handle: isize,
        open_chars: *const u32,
        close_chars: *const u32,
        count: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_set_fold_regions(
        editor_handle: isize,
        data: *const u8,
        size: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_toggle_fold(
        editor_handle: isize,
        line: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_fold_at(
        editor_handle: isize,
        line: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_unfold_at(
        editor_handle: isize,
        line: usize,
        out_size: *mut usize,
    ) -> *const u8;
    pub fn editor_fold_all(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_unfold_all(editor_handle: isize, out_size: *mut usize) -> *const u8;
    pub fn editor_is_line_visible(editor_handle: isize, line: usize) -> c_int;
    pub fn editor_get_visible_line_range(
        editor_handle: isize,
        out_start_line: *mut i32,
        out_end_line: *mut i32,
    );

    // Memory deallocation
    pub fn free_u16_string(string_ptr: isize);
    pub fn free_u8_string(string_ptr: isize);
    pub fn free_binary_data(data_ptr: isize);
}
