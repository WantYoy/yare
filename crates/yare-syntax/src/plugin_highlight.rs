use std::collections::HashSet;

use sweeteditor::StyleSpan;

use crate::theme::style_id_for_scope;

/// Declarative lexical highlight rules supplied by a plugin (`plugin.toml [highlight]`).
/// When a plugin declares these rules for a language, they take priority over built-in
/// Tree-sitter highlighting on `SpanLayer::Syntax`.
#[derive(Debug, Clone, Default)]
pub struct CustomHighlightRules {
    pub line_comments: Vec<String>,
    pub block_comment: Option<(String, String)>,
    pub string_delimiters: Vec<char>,
    pub keywords: Vec<String>,
    pub types: Vec<String>,
    pub constants: Vec<String>,
    pub prefix_rules: Vec<(String, String)>,
    pub case_insensitive: bool,
}

/// Highlights `source` using plugin-supplied declarative rules, emitting SweetEditor batch
/// spans with exact 0-based UTF-16 columns and lengths.
pub fn highlight_with_custom_rules(
    source: &str,
    rules: &CustomHighlightRules,
) -> Vec<(u32, Vec<StyleSpan>)> {
    let normalize = |s: &str| {
        if rules.case_insensitive {
            s.to_ascii_lowercase()
        } else {
            s.to_string()
        }
    };
    let keywords: HashSet<String> = rules.keywords.iter().map(|s| normalize(s)).collect();
    let types: HashSet<String> = rules.types.iter().map(|s| normalize(s)).collect();
    let constants: HashSet<String> = rules.constants.iter().map(|s| normalize(s)).collect();
    let string_delims: Vec<char> = if rules.string_delimiters.is_empty() {
        vec!['"', '\'']
    } else {
        rules.string_delimiters.clone()
    };

    let comment_style = style_id_for_scope("comment", &[]).unwrap_or(1);
    let keyword_style = style_id_for_scope("keyword", &[]).unwrap_or(2);
    let type_style = style_id_for_scope("type", &[]).unwrap_or(3);
    let fn_style = style_id_for_scope("function", &[]).unwrap_or(5);
    let string_style = style_id_for_scope("string", &[]).unwrap_or(9);
    let number_style = style_id_for_scope("number", &[]).unwrap_or(11);
    let constant_style = style_id_for_scope("constant", &[]).unwrap_or(12);

    let mut out: Vec<(u32, Vec<StyleSpan>)> = Vec::new();
    let mut in_block_comment = false;

    for (line_idx, raw_line) in source.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let bytes = line.as_bytes();
        let len = bytes.len();
        let mut spans: Vec<StyleSpan> = Vec::new();
        let mut i = 0usize;
        let mut col_u16 = 0u32;

        let advance_slice = |s: &str| -> u32 { s.encode_utf16().count() as u32 };

        while i < len {
            let rest = &line[i..];

            // 1. Inside multi-line block comment
            if in_block_comment {
                if let Some((_, close)) = &rules.block_comment
                    && !close.is_empty()
                    && let Some(rel) = rest.find(close.as_str())
                {
                    let end_i = i + rel + close.len();
                    let span_u16 = advance_slice(&line[i..end_i]);
                    if span_u16 > 0 {
                        spans.push(StyleSpan {
                            column: col_u16,
                            length: span_u16,
                            style_id: comment_style,
                        });
                    }
                    col_u16 += span_u16;
                    i = end_i;
                    in_block_comment = false;
                    continue;
                }
                let span_u16 = advance_slice(rest);
                if span_u16 > 0 {
                    spans.push(StyleSpan {
                        column: col_u16,
                        length: span_u16,
                        style_id: comment_style,
                    });
                }
                break;
            }

            // 2. Start of block comment
            if let Some((open, close)) = &rules.block_comment
                && !open.is_empty()
                && rest.starts_with(open.as_str())
            {
                let after_open = &line[i + open.len()..];
                if !close.is_empty()
                    && let Some(rel) = after_open.find(close.as_str())
                {
                    let end_i = i + open.len() + rel + close.len();
                    let span_u16 = advance_slice(&line[i..end_i]);
                    spans.push(StyleSpan {
                        column: col_u16,
                        length: span_u16,
                        style_id: comment_style,
                    });
                    col_u16 += span_u16;
                    i = end_i;
                } else {
                    let span_u16 = advance_slice(rest);
                    spans.push(StyleSpan {
                        column: col_u16,
                        length: span_u16,
                        style_id: comment_style,
                    });
                    in_block_comment = true;
                    break;
                }
                continue;
            }

            // 3. Single-line comment
            if rules
                .line_comments
                .iter()
                .any(|pfx| !pfx.is_empty() && rest.starts_with(pfx.as_str()))
            {
                let span_u16 = advance_slice(rest);
                if span_u16 > 0 {
                    spans.push(StyleSpan {
                        column: col_u16,
                        length: span_u16,
                        style_id: comment_style,
                    });
                }
                break;
            }

            let ch = rest.chars().next().unwrap();

            // 4. String literal
            if string_delims.contains(&ch) {
                let start_i = i;
                let start_col = col_u16;
                i += ch.len_utf8();
                col_u16 += ch.len_utf16() as u32;
                let mut escaped = false;
                while i < len {
                    let c = line[i..].chars().next().unwrap();
                    i += c.len_utf8();
                    col_u16 += c.len_utf16() as u32;
                    if escaped {
                        escaped = false;
                    } else if c == '\\' && ch != '`' {
                        escaped = true;
                    } else if c == ch {
                        break;
                    }
                }
                let span_u16 = col_u16 - start_col;
                if span_u16 > 0 && i > start_i {
                    spans.push(StyleSpan {
                        column: start_col,
                        length: span_u16,
                        style_id: string_style,
                    });
                }
                continue;
            }

            // 5. Plugin prefix rules (e.g. `@decorator`, `$VAR`)
            if let Some((prefix, scope)) = rules
                .prefix_rules
                .iter()
                .find(|(pfx, _)| !pfx.is_empty() && rest.starts_with(pfx.as_str()))
                && let Some(style_id) = style_id_for_scope(scope, &[])
            {
                let start_col = col_u16;
                let mut end_i = i + prefix.len();
                while end_i < len {
                    let c = line[end_i..].chars().next().unwrap();
                    if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
                        end_i += c.len_utf8();
                    } else {
                        break;
                    }
                }
                let span_u16 = advance_slice(&line[i..end_i]);
                if span_u16 > 0 {
                    spans.push(StyleSpan {
                        column: start_col,
                        length: span_u16,
                        style_id,
                    });
                }
                col_u16 += span_u16;
                i = end_i;
                continue;
            }

            // 6. Numeric literal
            if ch.is_ascii_digit() {
                let start_col = col_u16;
                let mut end_i = i + 1;
                while end_i < len
                    && (bytes[end_i].is_ascii_alphanumeric()
                        || matches!(bytes[end_i], b'_' | b'.'))
                {
                    end_i += 1;
                }
                let span_u16 = (end_i - i) as u32;
                spans.push(StyleSpan {
                    column: start_col,
                    length: span_u16,
                    style_id: number_style,
                });
                col_u16 += span_u16;
                i = end_i;
                continue;
            }

            // 7. Identifier / Keyword / Type / Constant / Call
            if ch.is_ascii_alphabetic() || ch == '_' {
                let start_col = col_u16;
                let mut end_i = i + 1;
                while end_i < len && (bytes[end_i].is_ascii_alphanumeric() || bytes[end_i] == b'_')
                {
                    end_i += 1;
                }
                let word = &line[i..end_i];
                let lookup = normalize(word);
                let style = if keywords.contains(&lookup) {
                    Some(keyword_style)
                } else if types.contains(&lookup) {
                    Some(type_style)
                } else if constants.contains(&lookup) {
                    Some(constant_style)
                } else if bytes.get(end_i) == Some(&b'(') {
                    Some(fn_style)
                } else {
                    None
                };
                let span_u16 = (end_i - i) as u32;
                if let Some(style_id) = style {
                    spans.push(StyleSpan {
                        column: start_col,
                        length: span_u16,
                        style_id,
                    });
                }
                col_u16 += span_u16;
                i = end_i;
                continue;
            }

            i += ch.len_utf8();
            col_u16 += ch.len_utf16() as u32;
        }

        if !spans.is_empty() {
            out.push((line_idx as u32, spans));
        }
    }

    out
}
