#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

#[repr(C)]
pub struct sl_engine_s {
    _private: [u8; 0],
}
#[repr(C)]
pub struct sl_analyzer_s {
    _private: [u8; 0],
}
#[repr(C)]
pub struct sl_document_s {
    _private: [u8; 0],
}

pub type sl_engine_t = *mut sl_engine_s;
pub type sl_analyzer_t = *mut sl_analyzer_s;
pub type sl_document_t = *mut sl_document_s;

pub type sl_error_t = c_int;

pub const SL_OK: sl_error_t = 0;
pub const SL_ERR_INVALID_HANDLE: sl_error_t = 1;
pub const SL_ERR_INVALID_ARG: sl_error_t = 2;
pub const SL_ERR_SYNTAX_NOT_FOUND: sl_error_t = 3;
pub const SL_ERR_BUFFER_TOO_SMALL: sl_error_t = 4;

pub const SL_ERR_JSON_PROPERTY_MISSED: sl_error_t = -1;
pub const SL_ERR_JSON_PROPERTY_INVALID: sl_error_t = -2;
pub const SL_ERR_PATTERN_INVALID: sl_error_t = -3;
pub const SL_ERR_STATE_INVALID: sl_error_t = -4;
pub const SL_ERR_JSON_INVALID: sl_error_t = -5;
pub const SL_ERR_FILE_NOT_EXISTS: sl_error_t = -6;
pub const SL_ERR_FILE_INVALID: sl_error_t = -7;
pub const SL_ERR_IMPORT_SYNTAX_NOT_FOUND: sl_error_t = -8;
pub const SL_ERR_STATE_REFERENCE_NOT_FOUND: sl_error_t = -9;
pub const SL_ERR_INLINE_STYLE_REF_NOT_FOUND: sl_error_t = -10;

pub type sl_column_unit_t = c_int;
pub const SL_COL_UTF8_BYTES: sl_column_unit_t = 0;
pub const SL_COL_UTF8_CODEPOINTS: sl_column_unit_t = 1;
pub const SL_COL_UTF16_CODE_UNITS: sl_column_unit_t = 2;

pub type sl_advance_status_t = c_int;
pub const SL_ADVANCE_COMPLETE: sl_advance_status_t = 0;
pub const SL_ADVANCE_BUDGET_EXCEEDED: sl_advance_status_t = 1;
pub const SL_ADVANCE_CANCELLED: sl_advance_status_t = 2;

pub type sl_highlight_mode_t = c_int;
pub const SL_HIGHLIGHT_EXACT: sl_highlight_mode_t = 0;
pub const SL_HIGHLIGHT_APPROXIMATE: sl_highlight_mode_t = 1;

pub const SL_STYLE_BOLD: u16 = 1;
pub const SL_STYLE_ITALIC: u16 = 2;
pub const SL_STYLE_STRIKETHROUGH: u16 = 4;

pub const SL_LINE_FLAG_TRUNCATED: u8 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct sl_error_info_t {
    pub code: sl_error_t,
    pub message: [c_char; 256],
}

impl Default for sl_error_info_t {
    fn default() -> Self {
        Self {
            code: SL_OK,
            message: [0; 256],
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct sl_style_t {
    pub foreground: i32,
    pub background: i32,
    pub flags: u16,
    pub reserved: u16,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct sl_token_t {
    pub start: u32,
    pub length: u32,
    pub style_id: u16,
    pub flags: u16,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct sl_line_entry_t {
    pub token_offset: u32,
    pub token_count: u32,
    pub end_state: u32,
    pub flags: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct sl_line_source_t {
    pub user_data: *mut c_void,
    pub line_count: Option<unsafe extern "C" fn(user_data: *mut c_void) -> u32>,
    pub read_line: Option<
        unsafe extern "C" fn(
            user_data: *mut c_void,
            line: u32,
            out_ptr: *mut *const c_char,
            out_len: *mut usize,
        ) -> bool,
    >,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct sl_line_edit_t {
    pub start_line: u32,
    pub old_end_line: u32,
    pub new_end_line: u32,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct sl_range_t {
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct sl_budget_t {
    pub max_lines: u32,
    pub max_bytes: u32,
    pub max_microseconds: u64,
    pub cancel_flag: *const i32,
}

impl Default for sl_budget_t {
    fn default() -> Self {
        Self {
            max_lines: 0,
            max_bytes: 0,
            max_microseconds: 0,
            cancel_flag: std::ptr::null(),
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct sl_analyzer_config_t {
    pub tab_size: i32,
    pub max_line_bytes: u32,
    pub regex_retry_limit: u64,
    pub approximate_lookback: u32,
    pub enable_indent_guides: bool,
    pub enable_bracket_pairs: bool,
}

impl Default for sl_analyzer_config_t {
    fn default() -> Self {
        Self {
            tab_size: 4,
            max_line_bytes: 0,
            regex_retry_limit: 0,
            approximate_lookback: 64,
            enable_indent_guides: true,
            enable_bracket_pairs: false,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct sl_edit_result_t {
    pub converged: bool,
    pub dirty_start_line: u32,
    pub dirty_line_count: u32,
    pub exact_frontier_line: u32,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct sl_advance_result_t {
    pub status: sl_advance_status_t,
    pub exact_frontier_line: u32,
    pub processed_lines: u32,
    pub has_state_change: bool,
    pub changed_start_line: u32,
    pub changed_line_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct sl_highlight_options_t {
    pub column_unit: sl_column_unit_t,
    pub mode: sl_highlight_mode_t,
    pub budget: sl_budget_t,
}

#[repr(C)]
pub struct sl_highlight_out_t {
    pub lines: *mut sl_line_entry_t,
    pub lines_capacity: u32,
    pub lines_count: u32,
    pub tokens: *mut sl_token_t,
    pub tokens_capacity: u32,
    pub tokens_count: u32,
    pub start_line: u32,
    pub total_line_count: u32,
    pub exact_frontier_line: u32,
    pub status: sl_advance_status_t,
    pub is_approximate: bool,
}

#[repr(C)]
pub struct sl_int_buffer_t {
    pub data: *mut i32,
    pub capacity: u32,
    pub length: u32,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct sl_bracket_match_t {
    pub self_line: u32,
    pub self_col: u32,
    pub self_len: u32,
    pub partner_line: u32,
    pub partner_col: u32,
    pub partner_len: u32,
}

unsafe extern "C" {
    pub fn sl_engine_create() -> sl_engine_t;
    pub fn sl_engine_destroy(engine: sl_engine_t);
    pub fn sl_engine_define_macro(engine: sl_engine_t, name: *const c_char) -> sl_error_t;
    pub fn sl_engine_undefine_macro(engine: sl_engine_t, name: *const c_char) -> sl_error_t;
    pub fn sl_engine_register_style(
        engine: sl_engine_t,
        name: *const c_char,
        style_id: i32,
    ) -> sl_error_t;
    pub fn sl_engine_style_name(engine: sl_engine_t, style_id: i32) -> *const c_char;
    pub fn sl_engine_compile_json(
        engine: sl_engine_t,
        json: *const c_char,
        inline_style: bool,
        out_error: *mut sl_error_info_t,
    ) -> sl_error_t;
    pub fn sl_engine_compile_file(
        engine: sl_engine_t,
        path: *const c_char,
        inline_style: bool,
        out_error: *mut sl_error_info_t,
    ) -> sl_error_t;
    pub fn sl_engine_get_palette(
        engine: sl_engine_t,
        syntax_name: *const c_char,
        out_styles: *mut sl_style_t,
        capacity: u32,
        out_count: *mut u32,
        out_has_inline: *mut bool,
    ) -> sl_error_t;
    pub fn sl_engine_highlight_text(
        engine: sl_engine_t,
        syntax_or_file: *const c_char,
        text: *const c_char,
        text_len: usize,
        column_unit: sl_column_unit_t,
        out: *mut sl_highlight_out_t,
    ) -> sl_error_t;
    pub fn sl_engine_analyze_indent_guides(
        engine: sl_engine_t,
        syntax_or_file: *const c_char,
        text: *const c_char,
        text_len: usize,
        tab_size: i32,
        out_buf: *mut sl_int_buffer_t,
    ) -> sl_error_t;

    pub fn sl_analyzer_create_for_document(
        engine: sl_engine_t,
        syntax_or_file: *const c_char,
        document: sl_document_t,
        config: *const sl_analyzer_config_t,
    ) -> sl_analyzer_t;
    pub fn sl_analyzer_destroy(analyzer: sl_analyzer_t);
    pub fn sl_analyzer_apply_edits(
        analyzer: sl_analyzer_t,
        edits: *const sl_line_edit_t,
        count: usize,
        local_budget: *const sl_budget_t,
        out_result: *mut sl_edit_result_t,
    ) -> sl_error_t;
    pub fn sl_analyzer_advance_highlight(
        analyzer: sl_analyzer_t,
        target_line: u32,
        budget: *const sl_budget_t,
        out_result: *mut sl_advance_result_t,
    ) -> sl_error_t;
    pub fn sl_analyzer_query_highlight(
        analyzer: sl_analyzer_t,
        start_line: u32,
        line_count: u32,
        options: *const sl_highlight_options_t,
        out: *mut sl_highlight_out_t,
    ) -> sl_error_t;
    pub fn sl_analyzer_query_indent_guides(
        analyzer: sl_analyzer_t,
        start_line: u32,
        line_count: u32,
        budget: *const sl_budget_t,
        out_buf: *mut sl_int_buffer_t,
    ) -> sl_error_t;
    pub fn sl_analyzer_highlight_frontier(analyzer: sl_analyzer_t) -> u32;

    pub fn sl_document_create(
        uri: *const c_char,
        text: *const c_char,
        text_len: usize,
    ) -> sl_document_t;
    pub fn sl_document_set_text(
        doc: sl_document_t,
        text: *const c_char,
        text_len: usize,
    ) -> sl_error_t;
    pub fn sl_document_line_count(doc: sl_document_t) -> u32;
    pub fn sl_document_patch(
        doc: sl_document_t,
        range: sl_range_t,
        new_text: *const c_char,
        new_text_len: usize,
        column_unit: sl_column_unit_t,
        out_edit: *mut sl_line_edit_t,
    ) -> sl_error_t;
    pub fn sl_document_destroy(doc: sl_document_t);
}
