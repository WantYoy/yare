use std::ffi::{CStr, CString};
use std::path::Path;
use std::sync::Arc;

use sweetline_sys as sys;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SweetLineError {
    #[error("failed to allocate SweetLine engine or document")]
    AllocationFailed,
    #[error("SweetLine compile error ({code}): {message}")]
    Compile { code: i32, message: String },
    #[error("SweetLine syntax not found: {0}")]
    SyntaxNotFound(String),
    #[error("SweetLine API error code {0}")]
    Api(i32),
    #[error("string contains interior NUL byte")]
    InvalidString,
}

impl SweetLineError {
    /// Returns `true` when compilation failed solely because an `importSyntax` target is not
    /// currently loaded in the engine.
    pub fn is_import_syntax_not_found(&self) -> bool {
        matches!(
            self,
            Self::Compile { code, .. } if *code == sys::SL_ERR_IMPORT_SYNTAX_NOT_FOUND
        )
    }
}

pub type Result<T> = std::result::Result<T, SweetLineError>;

/// Inline style entry returned by `SweetLineEngine::get_palette`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineStyle {
    pub foreground: i32,
    pub background: i32,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
}

/// UTF-16 token span emitted directly by SweetLine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightToken {
    pub start: u32,
    pub length: u32,
    pub style_id: u32,
}

/// Scope indentation guide emitted by SweetLine's Dyck structure analyzer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeIndentGuide {
    pub column: i32,
    pub start_line: i32,
    pub end_line: i32,
    pub nesting_level: i32,
}

/// Result of an incremental document edit applied to a `SweetLineSession`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditSummary {
    pub converged: bool,
    pub dirty_start_line: u32,
    pub dirty_line_count: u32,
    pub exact_frontier_line: u32,
}

/// Result of a budgeted viewport highlight query on a `SweetLineSession`.
#[derive(Debug, Clone)]
pub struct ViewportHighlight {
    pub start_line: u32,
    pub total_line_count: u32,
    pub exact_frontier_line: u32,
    pub is_approximate: bool,
    pub budget_exceeded: bool,
    /// Pairs of `(line_index, tokens)` for every line in `[start_line, start_line + count)`.
    pub lines: Vec<(u32, Vec<HighlightToken>)>,
}

fn to_cstring(s: &str) -> Result<CString> {
    CString::new(s).map_err(|_| SweetLineError::InvalidString)
}

fn extract_error_info(info: &sys::sl_error_info_t) -> SweetLineError {
    let msg = unsafe { CStr::from_ptr(info.message.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    SweetLineError::Compile {
        code: info.code,
        message: msg,
    }
}

/// Thread-safe handle to a compiled SweetLine engine.
///
/// Contains ZERO built-in syntaxes; callers compile external SweetLine JSON syntax files
/// dynamically via `compile_file` / `compile_json`.
pub struct SweetLineEngine {
    raw: sys::sl_engine_t,
}

// SweetLine guarantees compiled syntaxes and read-only queries on `Engine` are thread-safe.
// All mutations (`define_macro`, `register_style`, `compile_*`) require `&mut self`.
unsafe impl Send for SweetLineEngine {}
unsafe impl Sync for SweetLineEngine {}

impl Drop for SweetLineEngine {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { sys::sl_engine_destroy(self.raw) };
            self.raw = std::ptr::null_mut();
        }
    }
}

impl SweetLineEngine {
    pub fn new() -> Result<Self> {
        let raw = unsafe { sys::sl_engine_create() };
        if raw.is_null() {
            return Err(SweetLineError::AllocationFailed);
        }
        Ok(Self { raw })
    }

    pub fn define_macro(&mut self, name: &str) -> Result<()> {
        let c = to_cstring(name)?;
        let rc = unsafe { sys::sl_engine_define_macro(self.raw, c.as_ptr()) };
        if rc == sys::SL_OK {
            Ok(())
        } else {
            Err(SweetLineError::Api(rc))
        }
    }

    pub fn register_style(&mut self, name: &str, style_id: i32) -> Result<()> {
        let c = to_cstring(name)?;
        let rc = unsafe { sys::sl_engine_register_style(self.raw, c.as_ptr(), style_id) };
        if rc == sys::SL_OK {
            Ok(())
        } else {
            Err(SweetLineError::Api(rc))
        }
    }

    pub fn compile_json(&mut self, json: &str, inline_style: bool) -> Result<()> {
        let c = to_cstring(json)?;
        let mut err_info = sys::sl_error_info_t::default();
        let rc = unsafe {
            sys::sl_engine_compile_json(self.raw, c.as_ptr(), inline_style, &mut err_info)
        };
        if rc == sys::SL_OK {
            Ok(())
        } else {
            if err_info.code == sys::SL_OK {
                err_info.code = rc;
            }
            Err(extract_error_info(&err_info))
        }
    }

    pub fn compile_file(&mut self, path: &Path, inline_style: bool) -> Result<()> {
        let path_str = path.to_string_lossy();
        let c = to_cstring(&path_str)?;
        let mut err_info = sys::sl_error_info_t::default();
        let rc = unsafe {
            sys::sl_engine_compile_file(self.raw, c.as_ptr(), inline_style, &mut err_info)
        };
        if rc == sys::SL_OK {
            Ok(())
        } else {
            if err_info.code == sys::SL_OK {
                err_info.code = rc;
            }
            Err(extract_error_info(&err_info))
        }
    }

    pub fn get_palette(&self, syntax_name: &str) -> Result<(Vec<InlineStyle>, bool)> {
        let c = to_cstring(syntax_name)?;
        let mut count = 0u32;
        let mut has_inline = false;
        let rc = unsafe {
            sys::sl_engine_get_palette(
                self.raw,
                c.as_ptr(),
                std::ptr::null_mut(),
                0,
                &mut count,
                &mut has_inline,
            )
        };
        if rc == sys::SL_ERR_SYNTAX_NOT_FOUND {
            return Err(SweetLineError::SyntaxNotFound(syntax_name.to_string()));
        }
        if rc != sys::SL_OK && rc != sys::SL_ERR_BUFFER_TOO_SMALL {
            return Err(SweetLineError::Api(rc));
        }
        if count == 0 {
            return Ok((Vec::new(), has_inline));
        }
        let mut raw_styles = vec![sys::sl_style_t::default(); count as usize];
        let rc2 = unsafe {
            sys::sl_engine_get_palette(
                self.raw,
                c.as_ptr(),
                raw_styles.as_mut_ptr(),
                count,
                &mut count,
                &mut has_inline,
            )
        };
        if rc2 != sys::SL_OK {
            return Err(SweetLineError::Api(rc2));
        }
        let styles = raw_styles
            .into_iter()
            .take(count as usize)
            .map(|s| InlineStyle {
                foreground: s.foreground,
                background: s.background,
                bold: (s.flags & sys::SL_STYLE_BOLD) != 0,
                italic: (s.flags & sys::SL_STYLE_ITALIC) != 0,
                strikethrough: (s.flags & sys::SL_STYLE_STRIKETHROUGH) != 0,
            })
            .collect();
        Ok((styles, has_inline))
    }

    /// One-shot UTF-16 highlighting of `text` using a compiled SweetLine syntax name or filename.
    pub fn highlight_text(
        &self,
        syntax_or_file: &str,
        text: &str,
        style_id_offset: u32,
    ) -> Result<Vec<(u32, Vec<HighlightToken>)>> {
        let c_name = to_cstring(syntax_or_file)?;
        let line_hint = text.bytes().filter(|&b| b == b'\n').count().max(1) + 4;
        let mut line_buf = vec![sys::sl_line_entry_t::default(); line_hint];
        let mut tok_buf = vec![sys::sl_token_t::default(); (line_hint * 12).max(256)];

        for _ in 0..4 {
            let mut out = sys::sl_highlight_out_t {
                lines: line_buf.as_mut_ptr(),
                lines_capacity: line_buf.len() as u32,
                lines_count: 0,
                tokens: tok_buf.as_mut_ptr(),
                tokens_capacity: tok_buf.len() as u32,
                tokens_count: 0,
                start_line: 0,
                total_line_count: 0,
                exact_frontier_line: 0,
                status: sys::SL_ADVANCE_COMPLETE,
                is_approximate: false,
            };
            let rc = unsafe {
                sys::sl_engine_highlight_text(
                    self.raw,
                    c_name.as_ptr(),
                    text.as_ptr().cast(),
                    text.len(),
                    sys::SL_COL_UTF16_CODE_UNITS,
                    &mut out,
                )
            };
            if rc == sys::SL_OK {
                return Ok(decode_highlight_out(
                    &out,
                    &line_buf,
                    &tok_buf,
                    style_id_offset,
                    false,
                ));
            }
            if rc == sys::SL_ERR_BUFFER_TOO_SMALL {
                if out.lines_count as usize > line_buf.len() {
                    line_buf.resize(out.lines_count as usize + 16, sys::sl_line_entry_t::default());
                }
                if out.tokens_count as usize > tok_buf.len() {
                    tok_buf.resize(out.tokens_count as usize + 128, sys::sl_token_t::default());
                }
                continue;
            }
            if rc == sys::SL_ERR_SYNTAX_NOT_FOUND {
                return Err(SweetLineError::SyntaxNotFound(syntax_or_file.to_string()));
            }
            return Err(SweetLineError::Api(rc));
        }

        Err(SweetLineError::Api(sys::SL_ERR_BUFFER_TOO_SMALL))
    }

    /// Creates a per-document incremental `SweetLineSession` for `syntax_or_file`.
    pub fn create_session(
        self: &Arc<Self>,
        syntax_or_file: &str,
        uri: &str,
        initial_text: &str,
        tab_size: i32,
        style_id_offset: u32,
    ) -> Result<SweetLineSession> {
        let c_uri = to_cstring(uri)?;
        let c_syn = to_cstring(syntax_or_file)?;
        let doc = unsafe {
            sys::sl_document_create(
                c_uri.as_ptr(),
                initial_text.as_ptr().cast(),
                initial_text.len(),
            )
        };
        if doc.is_null() {
            return Err(SweetLineError::AllocationFailed);
        }
        let cfg = sys::sl_analyzer_config_t {
            tab_size: tab_size.max(1),
            max_line_bytes: 16 * 1024,
            regex_retry_limit: 0,
            approximate_lookback: 64,
            enable_indent_guides: true,
            enable_bracket_pairs: false,
        };
        let analyzer = unsafe {
            sys::sl_analyzer_create_for_document(self.raw, c_syn.as_ptr(), doc, &cfg)
        };
        if analyzer.is_null() {
            unsafe { sys::sl_document_destroy(doc) };
            return Err(SweetLineError::SyntaxNotFound(syntax_or_file.to_string()));
        }
        Ok(SweetLineSession {
            _engine: Arc::clone(self),
            syntax_name: syntax_or_file.to_string(),
            doc,
            analyzer,
            style_id_offset,
            line_buf: vec![sys::sl_line_entry_t::default(); 256],
            tok_buf: vec![sys::sl_token_t::default(); 2048],
            guide_buf: vec![0i32; 512],
        })
    }
}

/// Per-tab incremental SweetLine document + analyzer owning reusable output buffers.
pub struct SweetLineSession {
    _engine: Arc<SweetLineEngine>,
    syntax_name: String,
    doc: sys::sl_document_t,
    analyzer: sys::sl_analyzer_t,
    style_id_offset: u32,
    line_buf: Vec<sys::sl_line_entry_t>,
    tok_buf: Vec<sys::sl_token_t>,
    guide_buf: Vec<i32>,
}

unsafe impl Send for SweetLineSession {}

impl Drop for SweetLineSession {
    fn drop(&mut self) {
        if !self.analyzer.is_null() {
            unsafe { sys::sl_analyzer_destroy(self.analyzer) };
            self.analyzer = std::ptr::null_mut();
        }
        if !self.doc.is_null() {
            unsafe { sys::sl_document_destroy(self.doc) };
            self.doc = std::ptr::null_mut();
        }
    }
}

impl SweetLineSession {
    pub fn syntax_name(&self) -> &str {
        &self.syntax_name
    }

    pub fn line_count(&self) -> u32 {
        unsafe { sys::sl_document_line_count(self.doc) }
    }

    pub fn exact_frontier(&self) -> u32 {
        unsafe { sys::sl_analyzer_highlight_frontier(self.analyzer) }
    }

    /// Incrementally patches the internal chunked document at UTF-16 coordinates and notifies
    /// the SweetLine analyzer with a tight local convergence budget.
    pub fn patch_utf16(
        &mut self,
        start_line: u32,
        start_col: u32,
        end_line: u32,
        end_col: u32,
        new_text: &str,
    ) -> Result<EditSummary> {
        let range = sys::sl_range_t {
            start_line,
            start_col,
            end_line,
            end_col,
        };
        let mut line_edit = sys::sl_line_edit_t::default();
        let rc = unsafe {
            sys::sl_document_patch(
                self.doc,
                range,
                new_text.as_ptr().cast(),
                new_text.len(),
                sys::SL_COL_UTF16_CODE_UNITS,
                &mut line_edit,
            )
        };
        if rc != sys::SL_OK {
            return Err(SweetLineError::Api(rc));
        }

        let mut edit_res = sys::sl_edit_result_t::default();
        let rc2 = unsafe {
            sys::sl_analyzer_apply_edits(
                self.analyzer,
                &line_edit,
                1,
                std::ptr::null(),
                &mut edit_res,
            )
        };
        if rc2 != sys::SL_OK {
            return Err(SweetLineError::Api(rc2));
        }
        Ok(EditSummary {
            converged: edit_res.converged,
            dirty_start_line: edit_res.dirty_start_line,
            dirty_line_count: edit_res.dirty_line_count,
            exact_frontier_line: edit_res.exact_frontier_line,
        })
    }

    /// Replaces the entire text (e.g. after bulk operations or external sync) and resets incremental state.
    pub fn reset_full_text(&mut self, text: &str) -> Result<()> {
        let old_lines = self.line_count();
        let rc = unsafe {
            sys::sl_document_set_text(self.doc, text.as_ptr().cast(), text.len())
        };
        if rc != sys::SL_OK {
            return Err(SweetLineError::Api(rc));
        }
        let new_lines = self.line_count();
        let edit = sys::sl_line_edit_t {
            start_line: 0,
            old_end_line: old_lines.saturating_sub(1),
            new_end_line: new_lines.saturating_sub(1),
        };
        let budget = sys::sl_budget_t {
            max_lines: 64,
            max_bytes: 0,
            max_microseconds: 1500,
            cancel_flag: std::ptr::null(),
        };
        let mut edit_res = sys::sl_edit_result_t::default();
        let rc2 = unsafe {
            sys::sl_analyzer_apply_edits(self.analyzer, &edit, 1, &budget, &mut edit_res)
        };
        if rc2 != sys::SL_OK {
            return Err(SweetLineError::Api(rc2));
        }
        Ok(())
    }

    /// Cooperatively advances the exact lexical frontier toward `target_line` within `max_microseconds`.
    pub fn advance_highlight(&mut self, target_line: u32, max_microseconds: u64) -> Result<(bool, u32)> {
        let budget = sys::sl_budget_t {
            max_lines: 0,
            max_bytes: 0,
            max_microseconds,
            cancel_flag: std::ptr::null(),
        };
        let mut adv = sys::sl_advance_result_t::default();
        let rc = unsafe {
            sys::sl_analyzer_advance_highlight(self.analyzer, target_line, &budget, &mut adv)
        };
        if rc != sys::SL_OK {
            return Err(SweetLineError::Api(rc));
        }
        Ok((adv.has_state_change, adv.exact_frontier_line))
    }

    /// Queries UTF-16 highlight tokens for `[start_line, start_line + line_count)` with reusable buffers.
    pub fn query_viewport_highlight(
        &mut self,
        start_line: u32,
        line_count: u32,
        exact: bool,
        max_microseconds: u64,
    ) -> Result<ViewportHighlight> {
        let options = sys::sl_highlight_options_t {
            column_unit: sys::SL_COL_UTF16_CODE_UNITS,
            mode: if exact {
                sys::SL_HIGHLIGHT_EXACT
            } else {
                sys::SL_HIGHLIGHT_APPROXIMATE
            },
            budget: sys::sl_budget_t {
                max_lines: 0,
                max_bytes: 0,
                max_microseconds,
                cancel_flag: std::ptr::null(),
            },
        };

        for _ in 0..4 {
            let mut out = sys::sl_highlight_out_t {
                lines: self.line_buf.as_mut_ptr(),
                lines_capacity: self.line_buf.len() as u32,
                lines_count: 0,
                tokens: self.tok_buf.as_mut_ptr(),
                tokens_capacity: self.tok_buf.len() as u32,
                tokens_count: 0,
                start_line: 0,
                total_line_count: 0,
                exact_frontier_line: 0,
                status: sys::SL_ADVANCE_COMPLETE,
                is_approximate: false,
            };
            let rc = unsafe {
                sys::sl_analyzer_query_highlight(
                    self.analyzer,
                    start_line,
                    line_count,
                    &options,
                    &mut out,
                )
            };
            if rc == sys::SL_OK {
                let lines = decode_highlight_out(
                    &out,
                    &self.line_buf,
                    &self.tok_buf,
                    self.style_id_offset,
                    true,
                );
                return Ok(ViewportHighlight {
                    start_line: out.start_line,
                    total_line_count: out.total_line_count,
                    exact_frontier_line: out.exact_frontier_line,
                    is_approximate: out.is_approximate,
                    budget_exceeded: out.status == sys::SL_ADVANCE_BUDGET_EXCEEDED,
                    lines,
                });
            }
            if rc == sys::SL_ERR_BUFFER_TOO_SMALL {
                if out.lines_count as usize > self.line_buf.len() {
                    self.line_buf
                        .resize(out.lines_count as usize + 32, sys::sl_line_entry_t::default());
                }
                if out.tokens_count as usize > self.tok_buf.len() {
                    self.tok_buf
                        .resize(out.tokens_count as usize + 256, sys::sl_token_t::default());
                }
                continue;
            }
            return Err(SweetLineError::Api(rc));
        }
        Err(SweetLineError::Api(sys::SL_ERR_BUFFER_TOO_SMALL))
    }

    /// Queries scope-aware indentation guides from SweetLine's Dyck structure analyzer.
    pub fn query_indent_guides(
        &mut self,
        start_line: u32,
        line_count: u32,
        max_microseconds: u64,
    ) -> Result<Vec<ScopeIndentGuide>> {
        let budget = sys::sl_budget_t {
            max_lines: 0,
            max_bytes: 0,
            max_microseconds,
            cancel_flag: std::ptr::null(),
        };

        for _ in 0..4 {
            let mut buf = sys::sl_int_buffer_t {
                data: self.guide_buf.as_mut_ptr(),
                capacity: self.guide_buf.len() as u32,
                length: 0,
            };
            let rc = unsafe {
                sys::sl_analyzer_query_indent_guides(
                    self.analyzer,
                    start_line,
                    line_count,
                    &budget,
                    &mut buf,
                )
            };
            if rc == sys::SL_OK {
                return Ok(decode_indent_guides(&self.guide_buf[..buf.length as usize]));
            }
            if rc == sys::SL_ERR_BUFFER_TOO_SMALL {
                self.guide_buf.resize(buf.length as usize + 128, 0);
                continue;
            }
            return Err(SweetLineError::Api(rc));
        }
        Err(SweetLineError::Api(sys::SL_ERR_BUFFER_TOO_SMALL))
    }
}

fn decode_highlight_out(
    out: &sys::sl_highlight_out_t,
    line_buf: &[sys::sl_line_entry_t],
    tok_buf: &[sys::sl_token_t],
    style_id_offset: u32,
    include_empty_lines: bool,
) -> Vec<(u32, Vec<HighlightToken>)> {
    let lines_n = (out.lines_count as usize).min(line_buf.len());
    let toks_n = (out.tokens_count as usize).min(tok_buf.len());
    let mut result = Vec::with_capacity(lines_n);

    for (idx, entry) in line_buf.iter().take(lines_n).enumerate() {
        let line_no = out.start_line + idx as u32;
        let off = entry.token_offset as usize;
        let cnt = entry.token_count as usize;
        let mut line_tokens = Vec::with_capacity(cnt);
        if off < toks_n {
            let end = (off + cnt).min(toks_n);
            for tok in &tok_buf[off..end] {
                if tok.style_id == 0 || tok.length == 0 {
                    continue;
                }
                line_tokens.push(HighlightToken {
                    start: tok.start,
                    length: tok.length,
                    style_id: u32::from(tok.style_id) + style_id_offset,
                });
            }
        }
        if include_empty_lines || !line_tokens.is_empty() {
            result.push((line_no, line_tokens));
        }
    }
    result
}

/// Decodes SweetLine's `sl_int_buffer_t` binary indent guide layout:
/// Header (4): `[guide_count, line_state_count, start_line, total_line_count]`
/// Per guide: `[column, start_line, end_line, nesting_level, scope_rule_id, continues_before, continues_after, branch_count, (branch_line, branch_col) * branch_count]`
fn decode_indent_guides(data: &[i32]) -> Vec<ScopeIndentGuide> {
    if data.len() < 4 {
        return Vec::new();
    }
    let guide_count = data[0].max(0) as usize;
    let mut pos = 4usize;
    let mut out = Vec::with_capacity(guide_count);
    for _ in 0..guide_count {
        if pos + 8 > data.len() {
            break;
        }
        let column = data[pos];
        let start_line = data[pos + 1];
        let end_line = data[pos + 2];
        let nesting_level = data[pos + 3];
        let branch_count = data[pos + 7].max(0) as usize;
        pos += 8 + branch_count * 2;
        if end_line > start_line && column >= 0 {
            out.push(ScopeIndentGuide {
                column,
                start_line,
                end_line,
                nesting_level,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_external_json_syntax_and_highlights_utf16_incrementally() {
        let mut engine = SweetLineEngine::new().unwrap();
        engine.register_style("keyword", 1).unwrap();
        engine.register_style("string", 2).unwrap();
        engine.register_style("comment", 3).unwrap();

        let demo_syntax = r#"{
            "name": "demolang",
            "fileSuffixes": [".demo"],
            "keywords": {
                "keyword": ["fn", "let", "return"]
            },
            "states": {
                "default": [
                    { "useKeywords": "keyword" },
                    { "pattern": "//[^\\n]*", "style": "comment" },
                    { "pattern": "\"(?:\\\\.|[^\"\\\\])*\"", "style": "string" }
                ]
            },
            "scopeRules": {
                "rules": [
                    { "kind": "delimiter", "start": "{", "end": "}" }
                ]
            }
        }"#;
        engine.compile_json(demo_syntax, false).unwrap();

        let engine = Arc::new(engine);
        let src = "let s = \"你好🚀\"; // 注释\nfn main() {\n    return s;\n}\n";
        let mut session = engine
            .create_session("demolang", "test.demo", src, 4, 0)
            .unwrap();

        let vp = session.query_viewport_highlight(0, 4, true, 0).unwrap();
        let l0 = &vp.lines.iter().find(|(l, _)| *l == 0).unwrap().1;
        // `let` -> col 0 len 3 style 1
        assert!(l0.iter().any(|t| t.start == 0 && t.length == 3 && t.style_id == 1));
        // `"你好🚀"` -> UTF-16 col 8, len 6 (1 + 1 + 1 + 2 + 1)
        assert!(
            l0.iter().any(|t| t.start == 8 && t.length == 6 && t.style_id == 2),
            "expected UTF-16 string at col 8 len 6, got {l0:?}"
        );
        // `// 注释` -> UTF-16 col 16, style 3
        assert!(l0.iter().any(|t| t.start == 16 && t.style_id == 3));

        // Incremental UTF-16 edit: replace `return` with `let` on line 2
        let edit = session.patch_utf16(2, 4, 2, 10, "let").unwrap();
        assert!(edit.dirty_line_count >= 1);
        let vp2 = session.query_viewport_highlight(2, 1, true, 0).unwrap();
        let l2 = &vp2.lines[0].1;
        assert!(
            l2.iter().any(|t| t.start == 4 && t.length == 3 && t.style_id == 1),
            "expected incremental keyword token on line 2, got {l2:?}"
        );

        // Dyck scope indent guides
        let guides = session.query_indent_guides(0, 4, 0).unwrap();
        assert!(
            guides.iter().any(|g| g.start_line == 1 && g.end_line == 3),
            "expected scope guide for brace block 1..=3, got {guides:?}"
        );
    }
}
