use std::collections::HashMap;

use sweeteditor::{FoldRegion, IndentGuide, TextPosition};

/// Structural code folding regions and vertical indentation guides extracted from a document.
#[derive(Debug, Default, Clone)]
pub struct StructureAnalysis {
    pub fold_regions: Vec<FoldRegion>,
    pub indent_guides: Vec<IndentGuide>,
}

const MAX_ANALYZED_LINES: usize = 20_000;
const MAX_FOLD_REGIONS: usize = 4_096;

/// Analyzes `source` in a single fast pass to produce VS Code-style code folding regions and
/// indentation guides across brace languages (Rust/C/C++/JS/TS/Go/JSON), indentation languages
/// (Python/YAML/Bash), TOML/INI sections, Markdown headings, and multi-line comments.
pub fn analyze_structure(source: &str, tab_size: usize) -> StructureAnalysis {
    let tab_size = tab_size.max(1);
    let lines: Vec<&str> = source.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    if lines.len() < 2 || lines.len() > MAX_ANALYZED_LINES {
        return StructureAnalysis::default();
    }

    // Map `start_line -> (end_line, priority)` where higher priority wins when multiple rules
    // start on the same line (delimiters=3 > comments=2 > sections/headings/indent=1).
    let mut regions_by_start: HashMap<u32, (u32, u8)> = HashMap::new();
    let mut guides: Vec<IndentGuide> = Vec::new();

    // Pass 1: Balanced `{ }`, `[ ]`, `( )` blocks + `/* ... */` block comments
    #[derive(Clone, Copy)]
    struct OpenDelim {
        closing: u8,
        line: usize,
        indent_col: usize,
    }
    let mut delim_stack: Vec<OpenDelim> = Vec::with_capacity(32);
    let mut in_block_comment_start: Option<usize> = None;

    for (line_idx, line) in lines.iter().enumerate() {
        let bytes = line.as_bytes();
        let indent_col = leading_indent_chars(line);
        let mut i = 0usize;
        let mut in_string: Option<u8> = None;

        while i < bytes.len() {
            if let Some(comment_start) = in_block_comment_start {
                if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    if line_idx > comment_start {
                        insert_region(&mut regions_by_start, comment_start, line_idx, 2);
                    }
                    in_block_comment_start = None;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }

            if let Some(quote) = in_string {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    in_string = None;
                }
                i += 1;
                continue;
            }

            match bytes[i] {
                b'/' if bytes.get(i + 1) == Some(&b'/') => break,
                b'/' if bytes.get(i + 1) == Some(&b'*') => {
                    in_block_comment_start = Some(line_idx);
                    i += 2;
                }
                b'#' => {
                    // Only treat `#` as comment when outside `#include` / Rust `#[]` / `#!`
                    let prev_is_space_or_start = i == 0 || bytes[i - 1].is_ascii_whitespace();
                    let next = bytes.get(i + 1).copied();
                    let looks_like_attr_or_directive = matches!(next, Some(b'[' | b'!'))
                        || line[i..].starts_with("#include")
                        || line[i..].starts_with("#define")
                        || line[i..].starts_with("#if")
                        || line[i..].starts_with("#else")
                        || line[i..].starts_with("#elif")
                        || line[i..].starts_with("#endif")
                        || line[i..].starts_with("#pragma");
                    if prev_is_space_or_start && !looks_like_attr_or_directive {
                        break;
                    }
                    i += 1;
                }
                b'"' | b'`' => {
                    in_string = Some(bytes[i]);
                    i += 1;
                }
                b'\'' => {
                    // Avoid misinterpreting Rust lifetimes (`'a`, `'static`) as char literals
                    let is_char_lit = bytes.get(i + 1) == Some(&b'\\')
                        || bytes.get(i + 2) == Some(&b'\'');
                    if is_char_lit {
                        in_string = Some(b'\'');
                    }
                    i += 1;
                }
                b'{' | b'[' | b'(' => {
                    let closing = match bytes[i] {
                        b'{' => b'}',
                        b'[' => b']',
                        _ => b')',
                    };
                    delim_stack.push(OpenDelim {
                        closing,
                        line: line_idx,
                        indent_col,
                    });
                    i += 1;
                }
                b'}' | b']' | b')' => {
                    let target = bytes[i];
                    if let Some(pos) = delim_stack.iter().rposition(|d| d.closing == target) {
                        let open = delim_stack.remove(pos);
                        if line_idx > open.line {
                            insert_region(&mut regions_by_start, open.line, line_idx, 3);
                            if line_idx > open.line + 1 {
                                guides.push(IndentGuide {
                                    start: TextPosition {
                                        line: open.line as i32,
                                        column: open.indent_col as i32,
                                    },
                                    end: TextPosition {
                                        line: line_idx as i32,
                                        column: open.indent_col as i32,
                                    },
                                });
                            }
                        }
                    }
                    i += 1;
                }
                _ => i += 1,
            }
        }
    }

    // Pass 2: Consecutive single-line comment runs (`//` or `#`, >= 3 lines)
    let mut comment_run: Option<(usize, u8)> = None; // (start_line, kind: 1=//, 2=#)
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let kind = if trimmed.starts_with("//") {
            1
        } else if trimmed.starts_with("# ") || trimmed == "#" {
            2
        } else {
            0
        };
        match (comment_run, kind) {
            (Some((start, prev_k)), k) if k == prev_k => {
                if idx + 1 == lines.len() && idx >= start + 2 {
                    insert_region(&mut regions_by_start, start, idx, 2);
                }
            }
            (Some((start, _)), k) => {
                let end = idx.saturating_sub(1);
                if end >= start + 2 {
                    insert_region(&mut regions_by_start, start, end, 2);
                }
                comment_run = if k != 0 { Some((idx, k)) } else { None };
            }
            (None, k) if k != 0 => {
                comment_run = Some((idx, k));
            }
            _ => {}
        }
    }

    // Pass 3: Markdown `#` heading sections & TOML/INI `[section]` headers
    let mut heading_stack: Vec<(usize, usize)> = Vec::new(); // (level, line)
    let mut last_toml_section: Option<usize> = None;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if let Some(level) = markdown_heading_level(line) {
            while let Some(&(top_lvl, top_line)) = heading_stack.last() {
                if top_lvl >= level {
                    heading_stack.pop();
                    let end = last_non_blank_before(&lines, idx);
                    if end > top_line {
                        insert_region(&mut regions_by_start, top_line, end, 1);
                    }
                } else {
                    break;
                }
            }
            heading_stack.push((level, idx));
        } else if is_toml_section_header(trimmed) {
            if let Some(prev) = last_toml_section {
                let end = last_non_blank_before(&lines, idx);
                if end > prev {
                    insert_region(&mut regions_by_start, prev, end, 1);
                }
            }
            last_toml_section = Some(idx);
        }
    }
    let last_non_blank = last_non_blank_before(&lines, lines.len());
    for (_, start_line) in heading_stack {
        if last_non_blank > start_line {
            insert_region(&mut regions_by_start, start_line, last_non_blank, 1);
        }
    }
    if let Some(prev) = last_toml_section
        && last_non_blank > prev
    {
        insert_region(&mut regions_by_start, prev, last_non_blank, 1);
    }

    // Pass 4: Indentation-based folding & guides (Python, YAML, Bash, indented blocks)
    // Stack holds `(line_idx, visual_indent, char_indent_col)`.
    let mut indent_stack: Vec<(usize, usize, usize)> = Vec::with_capacity(32);
    let mut last_non_blank_seen = 0usize;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let vis_indent = visual_indent(line, tab_size);
        let char_col = leading_indent_chars(line);

        while let Some(&(top_line, top_indent, top_col)) = indent_stack.last() {
            if vis_indent <= top_indent {
                indent_stack.pop();
                // Avoid creating a bogus fold when the closing line itself is a closing delimiter
                // already paired by Pass 1.
                if last_non_blank_seen > top_line && !regions_by_start.contains_key(&(top_line as u32))
                {
                    let end = last_non_blank_seen;
                    if end > top_line {
                        insert_region(&mut regions_by_start, top_line, end, 1);
                        if end > top_line + 1 {
                            guides.push(IndentGuide {
                                start: TextPosition {
                                    line: top_line as i32,
                                    column: top_col as i32,
                                },
                                end: TextPosition {
                                    line: end as i32,
                                    column: top_col as i32,
                                },
                            });
                        }
                    }
                }
            } else {
                break;
            }
        }

        // Only push potential parent lines (don't treat standalone closing braces as parents)
        if !matches!(trimmed.as_bytes().first(), Some(b'}' | b']' | b')')) {
            indent_stack.push((idx, vis_indent, char_col));
        }
        last_non_blank_seen = idx;
    }

    for (top_line, _, top_col) in indent_stack {
        if last_non_blank_seen > top_line && !regions_by_start.contains_key(&(top_line as u32)) {
            insert_region(&mut regions_by_start, top_line, last_non_blank_seen, 1);
            if last_non_blank_seen > top_line + 1 {
                guides.push(IndentGuide {
                    start: TextPosition {
                        line: top_line as i32,
                        column: top_col as i32,
                    },
                    end: TextPosition {
                        line: last_non_blank_seen as i32,
                        column: top_col as i32,
                    },
                });
            }
        }
    }

    let mut fold_regions: Vec<FoldRegion> = regions_by_start
        .into_iter()
        .map(|(start_line, (end_line, _))| FoldRegion {
            start_line,
            end_line,
            collapsed: false,
        })
        .collect();
    fold_regions.sort_by_key(|r| (r.start_line, r.end_line));

    guides.sort_by_key(|g| (g.start.line, g.start.column, g.end.line));
    guides.dedup_by(|a, b| {
        a.start.line == b.start.line
            && a.start.column == b.start.column
            && a.end.line == b.end.line
    });

    StructureAnalysis {
        fold_regions,
        indent_guides: guides,
    }
}

fn insert_region(
    regions_by_start: &mut HashMap<u32, (u32, u8)>,
    start: usize,
    end: usize,
    priority: u8,
) {
    if end <= start || regions_by_start.len() >= MAX_FOLD_REGIONS {
        return;
    }
    let s = start as u32;
    let e = end as u32;
    match regions_by_start.get(&s).copied() {
        Some((prev_e, prev_p))
            if prev_p > priority || (prev_p == priority && prev_e >= e) => {}
        _ => {
            regions_by_start.insert(s, (e, priority));
        }
    }
}

fn visual_indent(line: &str, tab_size: usize) -> usize {
    let mut cols = 0usize;
    for b in line.bytes() {
        match b {
            b' ' => cols += 1,
            b'\t' => cols += tab_size - (cols % tab_size),
            _ => break,
        }
    }
    cols
}

fn leading_indent_chars(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ' || b == b'\t').count()
}

fn last_non_blank_before(lines: &[&str], exclusive_end: usize) -> usize {
    let mut idx = exclusive_end.min(lines.len());
    while idx > 0 {
        idx -= 1;
        if !lines[idx].trim().is_empty() {
            return idx;
        }
    }
    0
}

fn markdown_heading_level(line: &str) -> Option<usize> {
    if line.starts_with(' ') || line.starts_with('\t') {
        return None;
    }
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) && line.as_bytes().get(hashes) == Some(&b' ') {
        Some(hashes)
    } else {
        None
    }
}

fn is_toml_section_header(trimmed: &str) -> bool {
    if trimmed.starts_with("[[") && trimmed.ends_with("]]") && trimmed.len() > 4 {
        return true;
    }
    if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 2 {
        let inner = &trimmed[1..trimmed.len() - 1];
        // Exclude JSON arrays or Rust attributes like `[a, b]`
        return !inner.contains(',') && !inner.is_empty();
    }
    false
}
