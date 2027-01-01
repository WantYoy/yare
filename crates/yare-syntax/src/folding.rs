use sweeteditor::{FoldRegion, IndentGuide, TextPosition};

/// Pure language-agnostic indentation folding regions & vertical indentation guides.
///
/// Mirrors VS Code's two-layer folding model:
/// - Installed language plugins (via LSP `textDocument/foldingRange`, e.g. `gopls`,
///   `rust-analyzer`, `clangd`, `basedpyright`) own language-specific semantic folding.
/// - This module serves purely as the zero-language-knowledge indentation fallback when no
///   plugin is installed or when a plugin's LSP does not expose `foldingRangeProvider`
///   (e.g. plain text, YAML, logs, scratch buffers).
#[derive(Debug, Default, Clone)]
pub struct StructureAnalysis {
    pub fold_regions: Vec<FoldRegion>,
    pub indent_guides: Vec<IndentGuide>,
}

const MAX_ANALYZED_LINES: usize = 20_000;
const MAX_FOLD_REGIONS: usize = 4_096;

/// Computes language-agnostic indentation-based fold regions and vertical indent guides.
pub fn analyze_structure(source: &str, tab_size: usize) -> StructureAnalysis {
    let tab_size = tab_size.max(1);
    let lines: Vec<&str> = source
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if lines.len() < 2 || lines.len() > MAX_ANALYZED_LINES {
        return StructureAnalysis::default();
    }

    let mut fold_regions: Vec<FoldRegion> = Vec::new();
    let mut guides: Vec<IndentGuide> = Vec::new();
    // Monotonic stack of `(line_idx, visual_indent, char_indent_col)`.
    let mut stack: Vec<(usize, usize, usize)> = Vec::with_capacity(32);
    let mut last_non_blank_seen = 0usize;

    for (idx, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let vis_indent = visual_indent(line, tab_size);
        let char_col = leading_indent_chars(line);

        while let Some(&(top_line, top_indent, top_col)) = stack.last() {
            if vis_indent <= top_indent {
                stack.pop();
                if last_non_blank_seen > top_line && fold_regions.len() < MAX_FOLD_REGIONS {
                    fold_regions.push(FoldRegion {
                        start_line: top_line as u32,
                        end_line: last_non_blank_seen as u32,
                        collapsed: false,
                    });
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
            } else {
                break;
            }
        }

        stack.push((idx, vis_indent, char_col));
        last_non_blank_seen = idx;
    }

    for (top_line, _, top_col) in stack {
        if last_non_blank_seen > top_line && fold_regions.len() < MAX_FOLD_REGIONS {
            fold_regions.push(FoldRegion {
                start_line: top_line as u32,
                end_line: last_non_blank_seen as u32,
                collapsed: false,
            });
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

    fold_regions.sort_by_key(|r| (r.start_line, r.end_line));
    guides.sort_by_key(|g| (g.start.line, g.start.column, g.end.line));

    StructureAnalysis {
        fold_regions,
        indent_guides: guides,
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
