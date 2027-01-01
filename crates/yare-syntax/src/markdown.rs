use sweeteditor::StyleSpan;

use crate::highlighter::SyntaxEngine;
use crate::language::LanguageId;

// Style IDs registered by `theme::dark_syntax_styles()`
const STYLE_COMMENT: u32 = 1; // #6A9955 italic (blockquotes & HTML comments)
const STYLE_TYPE: u32 = 3; // #4EC9B0 (fence language tag, checkbox checked)
const STYLE_CODE: u32 = 9; // #CE9178 (inline code & plain fenced code blocks)
const STYLE_LINK_LABEL: u32 = 14; // #9CDCFE ([link text])
const STYLE_PUNCT: u32 = 15; // #D4D4D4 (fence delimiters, table pipes, HR)
const STYLE_HEADING: u32 = 29; // #569CD6 bold
const STYLE_BOLD: u32 = 30; // #569CD6 bold
const STYLE_ITALIC: u32 = 31; // #D4D4D4 italic
const STYLE_BOLD_ITALIC: u32 = 32; // #569CD6 bold+italic
const STYLE_STRIKE: u32 = 33; // #9D9D9D strikethrough
const STYLE_URL: u32 = 34; // #3794FF
const STYLE_LIST: u32 = 35; // #6796E6 bold

/// Highlights a UTF-8 Markdown document using VS Code Dark+ styling with exact UTF-16 columns,
/// including embedded Tree-sitter syntax highlighting inside fenced code blocks.
pub(crate) fn highlight_markdown(
    engine: &mut SyntaxEngine,
    source: &str,
) -> Vec<(u32, Vec<StyleSpan>)> {
    let lines: Vec<&str> = source
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut by_line: Vec<Vec<StyleSpan>> = vec![Vec::new(); lines.len()];

    struct ActiveFence {
        marker: u8, // b'`' or b'~'
        len: usize,
        lang: Option<LanguageId>,
        body_start_line: usize,
        body: String,
    }

    let mut fence: Option<ActiveFence> = None;
    let mut in_html_comment = false;

    for (idx, line) in lines.iter().enumerate() {
        // 1. Inside a fenced code block
        if let Some(active) = fence.as_mut() {
            if is_closing_fence(line, active.marker, active.len) {
                let finished = fence.take().unwrap();
                highlight_fenced_body(
                    engine,
                    finished.lang,
                    finished.body_start_line,
                    idx,
                    &finished.body,
                    &lines,
                    &mut by_line,
                );
                let len_u16 = utf16_len(line);
                if len_u16 > 0 {
                    by_line[idx].push(StyleSpan {
                        column: 0,
                        length: len_u16,
                        style_id: STYLE_PUNCT,
                    });
                }
            } else {
                if !active.body.is_empty() {
                    active.body.push('\n');
                }
                active.body.push_str(line);
            }
            continue;
        }

        // 2. Inside a multi-line HTML comment (`<!-- ... -->`)
        if in_html_comment {
            if let Some(close_rel) = line.find("-->") {
                let end_byte = close_rel + 3;
                let end_col = utf16_len(&line[..end_byte]);
                if end_col > 0 {
                    by_line[idx].push(StyleSpan {
                        column: 0,
                        length: end_col,
                        style_id: STYLE_COMMENT,
                    });
                }
                in_html_comment = false;
                if end_byte < line.len() {
                    highlight_inline(&line[end_byte..], end_col, &mut by_line[idx], &mut in_html_comment);
                }
            } else {
                let len_u16 = utf16_len(line);
                if len_u16 > 0 {
                    by_line[idx].push(StyleSpan {
                        column: 0,
                        length: len_u16,
                        style_id: STYLE_COMMENT,
                    });
                }
            }
            continue;
        }

        // 3. Opening fenced code block (` ```lang ` or ` ~~~lang `)
        if let Some((indent_bytes, marker, count, info_start)) = parse_opening_fence(line) {
            let fence_col = utf16_len(&line[..indent_bytes]);
            let delim_end = indent_bytes + count;
            by_line[idx].push(StyleSpan {
                column: fence_col,
                length: count as u32,
                style_id: STYLE_PUNCT,
            });
            let info = line[info_start..].trim();
            if !info.is_empty() {
                let info_col = utf16_len(&line[..info_start]);
                let info_len = utf16_len(&line[info_start..]);
                if info_len > 0 && info_start >= delim_end {
                    by_line[idx].push(StyleSpan {
                        column: info_col,
                        length: info_len,
                        style_id: STYLE_TYPE,
                    });
                }
            }
            fence = Some(ActiveFence {
                marker,
                len: count,
                lang: LanguageId::from_fence_tag(info),
                body_start_line: idx + 1,
                body: String::new(),
            });
            continue;
        }

        let trimmed_start = line.trim_start();
        let lead_bytes = line.len() - trimmed_start.len();
        let lead_col = utf16_len(&line[..lead_bytes]);

        // 4. ATX heading (`# Title` .. `###### Title`)
        if is_atx_heading(trimmed_start) {
            let len_u16 = utf16_len(trimmed_start);
            if len_u16 > 0 {
                by_line[idx].push(StyleSpan {
                    column: lead_col,
                    length: len_u16,
                    style_id: STYLE_HEADING,
                });
            }
            continue;
        }

        // 5. Setext heading underline (`===` / `---`) when preceded by non-empty text
        if idx > 0
            && !lines[idx - 1].trim().is_empty()
            && !lines[idx - 1].trim_start().starts_with(['#', '>', '-', '*', '+', '|'])
            && is_setext_underline(trimmed_start)
        {
            let prev_len = utf16_len(lines[idx - 1]);
            if prev_len > 0 {
                by_line[idx - 1].clear();
                by_line[idx - 1].push(StyleSpan {
                    column: 0,
                    length: prev_len,
                    style_id: STYLE_HEADING,
                });
            }
            let cur_len = utf16_len(trimmed_start);
            if cur_len > 0 {
                by_line[idx].push(StyleSpan {
                    column: lead_col,
                    length: cur_len,
                    style_id: STYLE_HEADING,
                });
            }
            continue;
        }

        // 6. Thematic break / horizontal rule (`---`, `***`, `___`)
        if is_horizontal_rule(trimmed_start) {
            let len_u16 = utf16_len(trimmed_start);
            if len_u16 > 0 {
                by_line[idx].push(StyleSpan {
                    column: lead_col,
                    length: len_u16,
                    style_id: STYLE_LIST,
                });
            }
            continue;
        }

        // 7. Blockquote (`> ...`)
        if trimmed_start.starts_with('>') {
            let mut q_end = 0usize;
            for b in trimmed_start.bytes() {
                if b == b'>' || b == b' ' {
                    q_end += 1;
                } else {
                    break;
                }
            }
            by_line[idx].push(StyleSpan {
                column: lead_col,
                length: q_end as u32,
                style_id: STYLE_LIST,
            });
            let rest = &trimmed_start[q_end..];
            let rest_len = utf16_len(rest);
            if rest_len > 0 {
                by_line[idx].push(StyleSpan {
                    column: lead_col + q_end as u32,
                    length: rest_len,
                    style_id: STYLE_COMMENT,
                });
            }
            continue;
        }

        // 8. List item marker (`- `, `* `, `+ `, `1. `, optional task checkbox `[ ]` / `[x]`)
        let mut content_byte_start = lead_bytes;
        let mut content_col_start = lead_col;
        if let Some(marker_bytes) = list_marker_bytes(trimmed_start) {
            by_line[idx].push(StyleSpan {
                column: lead_col,
                length: marker_bytes as u32,
                style_id: STYLE_LIST,
            });
            content_byte_start += marker_bytes;
            content_col_start += marker_bytes as u32;

            // Optional GFM task list checkbox (`[ ] ` or `[x] ` / `[X] `)
            let after_marker = &line[content_byte_start..];
            if after_marker.starts_with("[ ] ")
                || after_marker.starts_with("[x] ")
                || after_marker.starts_with("[X] ")
            {
                let checked = !after_marker.starts_with("[ ]");
                by_line[idx].push(StyleSpan {
                    column: content_col_start,
                    length: 3,
                    style_id: if checked { STYLE_TYPE } else { STYLE_LIST },
                });
                content_byte_start += 4;
                content_col_start += 4;
            }
        }

        // 9. Inline constructs on the remaining text (bold, italic, code, links, tables, HTML comments)
        highlight_inline(
            &line[content_byte_start..],
            content_col_start,
            &mut by_line[idx],
            &mut in_html_comment,
        );
    }

    // Handle an unclosed fenced code block at EOF gracefully
    if let Some(finished) = fence.take() {
        highlight_fenced_body(
            engine,
            finished.lang,
            finished.body_start_line,
            lines.len(),
            &finished.body,
            &lines,
            &mut by_line,
        );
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

fn highlight_fenced_body(
    engine: &mut SyntaxEngine,
    lang: Option<LanguageId>,
    start_line: usize,
    end_line_exclusive: usize,
    body: &str,
    all_lines: &[&str],
    by_line: &mut [Vec<StyleSpan>],
) {
    if start_line >= end_line_exclusive {
        return;
    }
    if let Some(inner_lang) = lang
        && inner_lang != LanguageId::Markdown
    {
        let inner_spans = engine.highlight(inner_lang, body);
        if !inner_spans.is_empty() {
            for (rel_line, spans) in inner_spans {
                let abs_line = start_line + rel_line as usize;
                if abs_line < end_line_exclusive {
                    by_line[abs_line].extend(spans);
                }
            }
            return;
        }
    }
    // Plain / unrecognized code fence: style uniformly as VS Code Markdown code block
    for (line_idx, text) in all_lines
        .iter()
        .enumerate()
        .take(end_line_exclusive)
        .skip(start_line)
    {
        let len_u16 = utf16_len(text);
        if len_u16 > 0 {
            by_line[line_idx].push(StyleSpan {
                column: 0,
                length: len_u16,
                style_id: STYLE_CODE,
            });
        }
    }
}

fn highlight_inline(
    text: &str,
    base_col: u32,
    spans: &mut Vec<StyleSpan>,
    in_html_comment: &mut bool,
) {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut col = base_col;

    while i < len {
        let rest = &text[i..];

        // Escaped punctuation (`\*`, `\``, `\[`, etc.)
        if bytes[i] == b'\\' && i + 1 < len {
            let next_ch = text[i + 1..].chars().next().unwrap();
            i += 1 + next_ch.len_utf8();
            col += 1 + next_ch.len_utf16() as u32;
            continue;
        }

        // HTML comment (`<!-- ... -->`)
        if let Some(after_open) = rest.strip_prefix("<!--") {
            if let Some(rel_end) = after_open.find("-->") {
                let end_i = i + 4 + rel_end + 3;
                let span_u16 = utf16_len(&text[i..end_i]);
                spans.push(StyleSpan {
                    column: col,
                    length: span_u16,
                    style_id: STYLE_COMMENT,
                });
                col += span_u16;
                i = end_i;
            } else {
                let span_u16 = utf16_len(rest);
                spans.push(StyleSpan {
                    column: col,
                    length: span_u16,
                    style_id: STYLE_COMMENT,
                });
                *in_html_comment = true;
                return;
            }
            continue;
        }

        // Inline code span (`` `code` `` or ``` ``code`` ```)
        if bytes[i] == b'`' {
            let ticks = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            let delim = &text[i..i + ticks];
            if let Some(rel_close) = rest[ticks..].find(delim) {
                let end_i = i + ticks + rel_close + ticks;
                let span_u16 = utf16_len(&text[i..end_i]);
                spans.push(StyleSpan {
                    column: col,
                    length: span_u16,
                    style_id: STYLE_CODE,
                });
                col += span_u16;
                i = end_i;
                continue;
            }
        }

        // Image / Link (`![alt](url)` or `[label](url)`)
        if (bytes[i] == b'[' || (bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[')))
            && let Some((label_end, url_start, url_end, total_end)) = parse_inline_link(rest)
        {
            let label_u16 = utf16_len(&rest[..label_end]);
            if label_u16 > 0 {
                spans.push(StyleSpan {
                    column: col,
                    length: label_u16,
                    style_id: STYLE_LINK_LABEL,
                });
            }
            let url_col = col + utf16_len(&rest[..url_start]);
            let url_u16 = utf16_len(&rest[url_start..url_end]);
            if url_u16 > 0 {
                spans.push(StyleSpan {
                    column: url_col,
                    length: url_u16,
                    style_id: STYLE_URL,
                });
            }
            col += utf16_len(&rest[..total_end]);
            i += total_end;
            continue;
        }

        // Autolink (`<https://...>` or `<http://...>`)
        if (rest.starts_with("<https://") || rest.starts_with("<http://"))
            && let Some(close) = rest.find('>')
        {
            let end_i = i + close + 1;
            let span_u16 = utf16_len(&text[i..end_i]);
            spans.push(StyleSpan {
                column: col,
                length: span_u16,
                style_id: STYLE_URL,
            });
            col += span_u16;
            i = end_i;
            continue;
        }

        // Strikethrough (`~~text~~`)
        if let Some(after_open) = rest.strip_prefix("~~")
            && after_open.len() > 2
            && !after_open.as_bytes()[0].is_ascii_whitespace()
            && let Some(rel_close) = after_open.find("~~")
            && rel_close > 0
        {
            let end_i = i + 2 + rel_close + 2;
            let span_u16 = utf16_len(&text[i..end_i]);
            spans.push(StyleSpan {
                column: col,
                length: span_u16,
                style_id: STYLE_STRIKE,
            });
            col += span_u16;
            i = end_i;
            continue;
        }

        // Bold+Italic (`***text***`), Bold (`**text**` / `__text__`), Italic (`*text*` / `_text_`)
        if matches!(bytes[i], b'*' | b'_') {
            let marker = bytes[i];
            let count = bytes[i..].iter().take_while(|&&b| b == marker).count().min(3);
            let prev_is_word = i > 0 && bytes[i - 1].is_ascii_alphanumeric();
            // Avoid triggering italic inside snake_case_identifiers
            if !(marker == b'_' && prev_is_word)
                && i + count < len
                && !bytes[i + count].is_ascii_whitespace()
            {
                let delim = &text[i..i + count];
                if let Some(rel_close) = find_closing_emphasis(&rest[count..], delim, marker) {
                    let end_i = i + count + rel_close + count;
                    let span_u16 = utf16_len(&text[i..end_i]);
                    let style_id = match count {
                        3 => STYLE_BOLD_ITALIC,
                        2 => STYLE_BOLD,
                        _ => STYLE_ITALIC,
                    };
                    spans.push(StyleSpan {
                        column: col,
                        length: span_u16,
                        style_id,
                    });
                    col += span_u16;
                    i = end_i;
                    continue;
                }
            }
        }

        // Table pipe separator
        if bytes[i] == b'|' {
            spans.push(StyleSpan {
                column: col,
                length: 1,
                style_id: STYLE_LIST,
            });
            i += 1;
            col += 1;
            continue;
        }

        let ch = rest.chars().next().unwrap();
        i += ch.len_utf8();
        col += ch.len_utf16() as u32;
    }
}

fn find_closing_emphasis(after_open: &str, delim: &str, marker: u8) -> Option<usize> {
    let mut search_from = 0usize;
    while let Some(rel) = after_open[search_from..].find(delim) {
        let pos = search_from + rel;
        let bytes = after_open.as_bytes();
        let preceded_by_space = pos > 0 && bytes[pos - 1].is_ascii_whitespace();
        let after_end = pos + delim.len();
        let followed_by_word =
            marker == b'_' && bytes.get(after_end).is_some_and(u8::is_ascii_alphanumeric);
        if pos > 0 && !preceded_by_space && !followed_by_word {
            return Some(pos);
        }
        search_from = pos + 1;
    }
    None
}

fn parse_inline_link(rest: &str) -> Option<(usize, usize, usize, usize)> {
    let open_bracket = if rest.starts_with("![") { 1 } else { 0 };
    let close_bracket = rest[open_bracket + 1..].find(']')? + open_bracket + 1;
    let after_bracket = close_bracket + 1;
    if rest.as_bytes().get(after_bracket) != Some(&b'(') {
        return None;
    }
    let url_start = after_bracket + 1;
    let mut depth = 1usize;
    let mut pos = url_start;
    let bytes = rest.as_bytes();
    while pos < bytes.len() {
        match bytes[pos] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((after_bracket, url_start, pos, pos + 1));
                }
            }
            _ => {}
        }
        pos += 1;
    }
    None
}

fn parse_opening_fence(line: &str) -> Option<(usize, u8, usize, usize)> {
    let bytes = line.as_bytes();
    let indent = bytes.iter().take_while(|&&b| b == b' ').count();
    if indent > 3 || indent >= bytes.len() {
        return None;
    }
    let marker = bytes[indent];
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let count = bytes[indent..].iter().take_while(|&&b| b == marker).count();
    if count < 3 {
        return None;
    }
    let info_start = indent + count;
    // Backtick fence info strings cannot contain backticks (otherwise it's an inline code span)
    if marker == b'`' && line[info_start..].contains('`') {
        return None;
    }
    Some((indent, marker, count, info_start))
}

fn is_closing_fence(line: &str, marker: u8, min_len: usize) -> bool {
    let bytes = line.as_bytes();
    let indent = bytes.iter().take_while(|&&b| b == b' ').count();
    if indent > 3 || indent >= bytes.len() || bytes[indent] != marker {
        return false;
    }
    let count = bytes[indent..].iter().take_while(|&&b| b == marker).count();
    count >= min_len && line[indent + count..].trim().is_empty()
}

fn is_atx_heading(trimmed: &str) -> bool {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&hashes)
        && trimmed
            .as_bytes()
            .get(hashes)
            .is_none_or(|&b| b == b' ' || b == b'\t')
}

fn is_setext_underline(trimmed: &str) -> bool {
    let s = trimmed.trim_end();
    s.len() >= 2 && (s.bytes().all(|b| b == b'=') || s.bytes().all(|b| b == b'-'))
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    let non_ws: Vec<u8> = trimmed
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    non_ws.len() >= 3
        && matches!(non_ws[0], b'-' | b'*' | b'_')
        && non_ws.iter().all(|&b| b == non_ws[0])
}

fn list_marker_bytes(trimmed: &str) -> Option<usize> {
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && matches!(bytes[0], b'-' | b'*' | b'+') && bytes[1] == b' ' {
        return Some(2);
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if (1..=9).contains(&digits)
        && matches!(bytes.get(digits), Some(b'.' | b')'))
        && bytes.get(digits + 1) == Some(&b' ')
    {
        return Some(digits + 2);
    }
    None
}

#[inline]
fn utf16_len(s: &str) -> u32 {
    if s.is_ascii() {
        s.len() as u32
    } else {
        s.encode_utf16().count() as u32
    }
}
