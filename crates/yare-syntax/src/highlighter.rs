use std::collections::HashMap;

use sweeteditor::StyleSpan;
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

use crate::language::LanguageId;
use crate::theme::HIGHLIGHT_NAMES;

pub struct SyntaxEngine {
    highlighter: Highlighter,
    configs: HashMap<LanguageId, HighlightConfiguration>,
}

impl Default for SyntaxEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntaxEngine {
    pub fn new() -> Self {
        Self {
            highlighter: Highlighter::new(),
            configs: HashMap::new(),
        }
    }

    /// Highlights a full UTF-8 document and emits SweetEditor batch line spans
    /// using 0-based **UTF-16 code unit** columns and lengths.
    pub fn highlight(&mut self, lang: LanguageId, source: &str) -> Vec<(u32, Vec<StyleSpan>)> {
        if lang == LanguageId::Markdown {
            return crate::markdown::highlight_markdown(self, source);
        }
        // Ensure config exists before borrowing both `highlighter` and `configs`.
        if let std::collections::hash_map::Entry::Vacant(e) = self.configs.entry(lang) {
            if let Some(mut cfg) = build_config(lang) {
                cfg.configure(HIGHLIGHT_NAMES);
                e.insert(cfg);
            } else {
                return Vec::new();
            }
        }
        let Some(config) = self.configs.get(&lang) else {
            return Vec::new();
        };

        let line_index = LineIndex::new(source);
        let mut by_line: Vec<Vec<StyleSpan>> = vec![Vec::new(); line_index.line_count()];
        let mut style_stack: Vec<u32> = Vec::with_capacity(8);

        let Ok(events) =
            self.highlighter
                .highlight(config, source.as_bytes(), None, None, |_| None)
        else {
            return Vec::new();
        };

        for event in events {
            let Ok(event) = event else { break };
            match event {
                HighlightEvent::HighlightStart(hl) => {
                    style_stack.push((hl.0 + 1) as u32);
                }
                HighlightEvent::HighlightEnd => {
                    style_stack.pop();
                }
                HighlightEvent::Source { start, end } => {
                    let Some(&style_id) = style_stack.last() else {
                        continue;
                    };
                    if start >= end || end > source.len() {
                        continue;
                    }
                    emit_range_spans(source, &line_index, start, end, style_id, &mut by_line);
                }
            }
        }

        by_line
            .into_iter()
            .enumerate()
            .filter(|(_, spans)| !spans.is_empty())
            .map(|(line, mut spans)| {
                spans.sort_by_key(|s| s.column);
                (line as u32, spans)
            })
            .collect()
    }
}

fn build_config(lang: LanguageId) -> Option<HighlightConfiguration> {
    let result = match lang {
        LanguageId::Rust => HighlightConfiguration::new(
            tree_sitter_rust::LANGUAGE.into(),
            "rust",
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            tree_sitter_rust::INJECTIONS_QUERY,
            "",
        ),
        LanguageId::Python => HighlightConfiguration::new(
            tree_sitter_python::LANGUAGE.into(),
            "python",
            tree_sitter_python::HIGHLIGHTS_QUERY,
            "",
            "",
        ),
        LanguageId::JavaScript => HighlightConfiguration::new(
            tree_sitter_javascript::LANGUAGE.into(),
            "javascript",
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::INJECTIONS_QUERY,
            tree_sitter_javascript::LOCALS_QUERY,
        ),
        LanguageId::TypeScript => HighlightConfiguration::new(
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            "typescript",
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
            "",
            tree_sitter_typescript::LOCALS_QUERY,
        ),
        LanguageId::Tsx => HighlightConfiguration::new(
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            "tsx",
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
            "",
            tree_sitter_typescript::LOCALS_QUERY,
        ),
        LanguageId::C => HighlightConfiguration::new(
            tree_sitter_c::LANGUAGE.into(),
            "c",
            tree_sitter_c::HIGHLIGHT_QUERY,
            "",
            "",
        ),
        LanguageId::Cpp => HighlightConfiguration::new(
            tree_sitter_cpp::LANGUAGE.into(),
            "cpp",
            tree_sitter_cpp::HIGHLIGHT_QUERY,
            "",
            "",
        ),
        LanguageId::Go => HighlightConfiguration::new(
            tree_sitter_go::LANGUAGE.into(),
            "go",
            tree_sitter_go::HIGHLIGHTS_QUERY,
            "",
            "",
        ),
        LanguageId::Json => HighlightConfiguration::new(
            tree_sitter_json::LANGUAGE.into(),
            "json",
            tree_sitter_json::HIGHLIGHTS_QUERY,
            "",
            "",
        ),
        LanguageId::Bash => HighlightConfiguration::new(
            tree_sitter_bash::LANGUAGE.into(),
            "bash",
            tree_sitter_bash::HIGHLIGHT_QUERY,
            "",
            "",
        ),
        LanguageId::Toml => HighlightConfiguration::new(
            tree_sitter_toml_ng::LANGUAGE.into(),
            "toml",
            tree_sitter_toml_ng::HIGHLIGHTS_QUERY,
            "",
            "",
        ),
        LanguageId::Markdown => return None,
    };
    result.ok()
}

struct LineIndex {
    /// Byte offset of each line's start.
    starts: Vec<usize>,
    /// Whether each line contains only ASCII bytes (enables O(1) byte -> UTF-16 column).
    is_ascii: Vec<bool>,
}

impl LineIndex {
    fn new(source: &str) -> Self {
        let bytes = source.as_bytes();
        let mut starts = vec![0usize];
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        let mut is_ascii = Vec::with_capacity(starts.len());
        for line_idx in 0..starts.len() {
            let start = starts[line_idx];
            let end = if line_idx + 1 < starts.len() {
                starts[line_idx + 1]
            } else {
                bytes.len()
            };
            is_ascii.push(bytes[start..end].is_ascii());
        }
        Self { starts, is_ascii }
    }

    fn line_count(&self) -> usize {
        self.starts.len()
    }

    fn line_of_byte(&self, byte_offset: usize) -> usize {
        match self.starts.binary_search(&byte_offset) {
            Ok(idx) => idx,
            Err(next) => next.saturating_sub(1),
        }
    }

    fn line_end_without_newline(&self, source: &str, line: usize) -> usize {
        let raw_end = if line + 1 < self.starts.len() {
            self.starts[line + 1].saturating_sub(1)
        } else {
            source.len()
        };
        if raw_end > self.starts[line] && source.as_bytes().get(raw_end - 1) == Some(&b'\r') {
            raw_end - 1
        } else {
            raw_end
        }
    }

    fn utf16_col(&self, source: &str, line: usize, byte_offset: usize) -> u32 {
        let line_start = self.starts[line];
        if byte_offset <= line_start {
            return 0;
        }
        if self.is_ascii[line] {
            return (byte_offset - line_start) as u32;
        }
        source
            .get(line_start..byte_offset)
            .map(|s| s.encode_utf16().count() as u32)
            .unwrap_or(0)
    }

    fn utf16_len(&self, source: &str, line: usize, start: usize, end: usize) -> u32 {
        if end <= start {
            return 0;
        }
        if self.is_ascii[line] {
            return (end - start) as u32;
        }
        source
            .get(start..end)
            .map(|s| s.encode_utf16().count() as u32)
            .unwrap_or(0)
    }
}

fn emit_range_spans(
    source: &str,
    index: &LineIndex,
    start: usize,
    end: usize,
    style_id: u32,
    by_line: &mut [Vec<StyleSpan>],
) {
    let start_line = index.line_of_byte(start);
    let end_line = index.line_of_byte(end.saturating_sub(1));

    for line in start_line..=end_line {
        let line_start = index.starts[line];
        let line_end = index.line_end_without_newline(source, line);
        let seg_start = start.max(line_start).min(line_end);
        let seg_end = end.min(line_end);
        if seg_end <= seg_start {
            continue;
        }
        let col = index.utf16_col(source, line, seg_start);
        let len = index.utf16_len(source, line, seg_start, seg_end);
        if len > 0 {
            by_line[line].push(StyleSpan {
                column: col,
                length: len,
                style_id,
            });
        }
    }
}
