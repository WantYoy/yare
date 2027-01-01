use std::collections::HashMap;
use std::path::PathBuf;

use sweeteditor::StyleSpan;
use syntect::parsing::{ParseState, ScopeStack, SyntaxSet, SyntaxSetBuilder};

use crate::theme::TokenPalette;
use crate::tm_convert::load_external_grammar;

/// External TextMate / Sublime grammar descriptor supplied dynamically from an installed `.vsix`.
#[derive(Debug, Clone)]
pub struct ExternalGrammarSpec {
    pub language_id: Option<String>,
    pub scope_name: String,
    pub path: PathBuf,
    pub extensions: Vec<String>,
}

/// Pure dynamic TextMate highlighting engine.
///
/// Starts completely empty (`0` built-in grammars). All grammars are loaded at runtime from
/// user-installed external `.vsix` extensions via `rebuild_from_grammars()`.
pub struct SyntaxEngine {
    syntax_set: SyntaxSet,
    /// Maps lowercase `language_id` -> TextMate `scopeName`
    lang_to_scope: HashMap<String, String>,
    /// Maps lowercase file extension -> TextMate `scopeName`
    ext_to_scope: HashMap<String, String>,
}

impl Default for SyntaxEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntaxEngine {
    /// Creates an empty syntax engine with ZERO built-in languages.
    pub fn new() -> Self {
        let builder = SyntaxSetBuilder::new();
        Self {
            syntax_set: builder.build(),
            lang_to_scope: HashMap::new(),
            ext_to_scope: HashMap::new(),
        }
    }

    /// Rebuilds the dynamic TextMate grammar set from currently installed & enabled `.vsix` extensions.
    /// Returns any non-fatal grammar load warnings so the UI or logs can report them cleanly.
    pub fn rebuild_from_grammars(&mut self, specs: &[ExternalGrammarSpec]) -> Vec<String> {
        let mut builder = SyntaxSetBuilder::new();
        let mut lang_to_scope = HashMap::new();
        let mut ext_to_scope = HashMap::new();
        let mut warnings = Vec::new();

        for spec in specs {
            match load_external_grammar(&spec.path, &spec.extensions, Some(&spec.scope_name)) {
                Ok(def) => {
                    let scope = def.scope.build_string();
                    if let Some(lang) = &spec.language_id {
                        lang_to_scope.insert(lang.to_ascii_lowercase(), scope.clone());
                    }
                    for ext in &spec.extensions {
                        let clean = ext.trim().trim_start_matches('.').to_ascii_lowercase();
                        if !clean.is_empty() {
                            ext_to_scope.insert(clean, scope.clone());
                        }
                    }
                    builder.add(def);
                }
                Err(err) => {
                    let msg = format!("{}: {err:#}", spec.path.display());
                    tracing::warn!("skipping external grammar: {msg}");
                    warnings.push(msg);
                }
            }
        }

        self.syntax_set = builder.build();
        self.lang_to_scope = lang_to_scope;
        self.ext_to_scope = ext_to_scope;
        warnings
    }

    pub fn loaded_grammar_count(&self) -> usize {
        self.syntax_set.syntaxes().len()
    }

    /// Highlights `source` using the dynamically loaded external TextMate grammar matching
    /// `language_id` or `file_path`, mapping TextMate scope stacks through `palette` with exact
    /// 0-based UTF-16 columns and lengths.
    pub fn highlight(
        &self,
        language_id: Option<&str>,
        file_path: &str,
        source: &str,
        palette: &TokenPalette,
    ) -> Vec<(u32, Vec<StyleSpan>)> {
        let Some(syntax_ref) = self.find_syntax(language_id, file_path) else {
            return Vec::new();
        };

        let mut parse_state = ParseState::new(syntax_ref);
        let mut scope_stack = ScopeStack::new();
        let mut result: Vec<(u32, Vec<StyleSpan>)> = Vec::new();

        // Cap massive files cleanly so interactive editing stays instantaneous
        const MAX_HIGHLIGHT_LINES: usize = 25_000;

        for (line_idx, raw_line) in source.split('\n').take(MAX_HIGHLIGHT_LINES).enumerate() {
            let line_no_cr = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            let mut line_with_nl = String::with_capacity(line_no_cr.len() + 1);
            line_with_nl.push_str(line_no_cr);
            line_with_nl.push('\n');

            let Ok(ops) = parse_state.parse_line(&line_with_nl, &self.syntax_set) else {
                continue;
            };

            let line_bytes_len = line_no_cr.len();
            let is_ascii = line_no_cr.is_ascii();
            let mut spans: Vec<StyleSpan> = Vec::new();
            let mut prev_byte = 0usize;
            let mut prev_u16 = 0u32;

            for (byte_pos, op) in ops {
                let clamped = byte_pos.min(line_bytes_len);
                if clamped > prev_byte {
                    let seg = &line_no_cr[prev_byte..clamped];
                    let seg_u16 = if is_ascii {
                        (clamped - prev_byte) as u32
                    } else {
                        seg.encode_utf16().count() as u32
                    };
                    if seg_u16 > 0
                        && let Some(style_id) = palette.match_scope_stack(&scope_stack)
                    {
                        if let Some(last) = spans.last_mut()
                            && last.style_id == style_id
                            && last.column + last.length == prev_u16
                        {
                            last.length += seg_u16;
                        } else {
                            spans.push(StyleSpan {
                                column: prev_u16,
                                length: seg_u16,
                                style_id,
                            });
                        }
                    }
                    prev_byte = clamped;
                    prev_u16 += seg_u16;
                }
                let _ = scope_stack.apply(&op);
            }

            if prev_byte < line_bytes_len {
                let seg = &line_no_cr[prev_byte..line_bytes_len];
                let seg_u16 = if is_ascii {
                    (line_bytes_len - prev_byte) as u32
                } else {
                    seg.encode_utf16().count() as u32
                };
                if seg_u16 > 0
                    && let Some(style_id) = palette.match_scope_stack(&scope_stack)
                {
                    if let Some(last) = spans.last_mut()
                        && last.style_id == style_id
                        && last.column + last.length == prev_u16
                    {
                        last.length += seg_u16;
                    } else {
                        spans.push(StyleSpan {
                            column: prev_u16,
                            length: seg_u16,
                            style_id,
                        });
                    }
                }
            }

            if !spans.is_empty() {
                result.push((line_idx as u32, spans));
            }
        }

        result
    }

    fn find_syntax(
        &self,
        language_id: Option<&str>,
        file_path: &str,
    ) -> Option<&syntect::parsing::SyntaxReference> {
        if let Some(lang) = language_id
            && let Some(scope_str) = self.lang_to_scope.get(&lang.to_ascii_lowercase())
            && let Ok(scope) = scope_str.parse::<syntect::parsing::Scope>()
            && let Some(syn) = self.syntax_set.find_syntax_by_scope(scope)
        {
            return Some(syn);
        }

        let filename = file_path.rsplit(['/', '\\']).next().unwrap_or(file_path);
        if let Some((_, ext)) = filename.rsplit_once('.') {
            let lower = ext.to_ascii_lowercase();
            if let Some(scope_str) = self.ext_to_scope.get(&lower)
                && let Ok(scope) = scope_str.parse::<syntect::parsing::Scope>()
                && let Some(syn) = self.syntax_set.find_syntax_by_scope(scope)
            {
                return Some(syn);
            }
            if let Some(syn) = self.syntax_set.find_syntax_by_extension(&lower) {
                return Some(syn);
            }
        }

        None
    }
}
