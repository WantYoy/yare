use std::collections::BTreeMap;

use fancy_regex::Regex;
use sweeteditor::{FoldRegion, IndentGuide, TextPosition};

/// Pure language-agnostic & plugin-driven folding regions and vertical indentation guides.
///
/// Mirrors VS Code's layered folding architecture with **zero hardcoded language rules**:
/// 1. Installed LSP servers (`textDocument/foldingRange`) own semantic folding when active,
///    enhanced with external plugin `[[folding]]` display rules (`prefix`, `collapsed_text`).
/// 2. External plugin declarations (`[[folding]]` in `plugin.toml` + `folding.markers`/`offSide`
///    in `language-configuration.json`) drive standalone region detection (fences, markers,
///    hierarchical sections, consecutive groups, balanced delimiters) and collapsed display.
/// 3. Language-agnostic indentation analysis fills in any remaining indented blocks and works
///    even when no plugin is installed (plain text, YAML, logs, scratch buffers).
#[derive(Debug, Default, Clone)]
pub struct StructureAnalysis {
    pub fold_regions: Vec<FoldRegion>,
    pub indent_guides: Vec<IndentGuide>,
}

/// Language context extracted dynamically from a plugin's `language-configuration.json`.
#[derive(Debug, Clone, Default)]
pub struct LanguageFoldingContext {
    pub line_comment: Option<String>,
    pub block_comment: Option<(String, String)>,
    pub single_quote_strings: bool,
    pub backtick_strings: bool,
    pub off_side: bool,
    pub start_marker: Option<String>,
    pub end_marker: Option<String>,
}

/// Declarative folding rule converted from an external plugin's `[[folding]]` entry.
#[derive(Debug, Clone, Default)]
pub struct FoldingRuleSpec {
    pub kind: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub nested: Option<bool>,
    pub include_end: Option<bool>,
    pub opaque: bool,
    pub fence: Option<String>,
    pub group: Option<String>,
    pub min_lines: Option<usize>,
    pub section: Option<String>,
    pub delimiters: Option<(String, String)>,
    pub prefix: Option<String>,
    pub replace_line: bool,
    pub collapsed_text: Option<String>,
}

impl FoldingRuleSpec {
    fn is_region_detector(&self) -> bool {
        (non_empty(&self.start).is_some() && non_empty(&self.end).is_some())
            || non_empty(&self.fence).is_some()
            || non_empty(&self.group).is_some()
            || non_empty(&self.section).is_some()
            || self
                .delimiters
                .as_ref()
                .is_some_and(|(o, c)| !o.is_empty() && !c.is_empty())
    }

    fn compute_display(&self, start_line_text: &str) -> Option<(Option<u32>, Option<String>)> {
        let indent_bytes = leading_indent_chars(start_line_text);
        let indent_utf16 = start_line_text[..indent_bytes].encode_utf16().count() as u32;
        let trimmed = &start_line_text[indent_bytes..];

        let start_column = if let Some(prefix) = self.prefix.as_deref().filter(|s| !s.is_empty()) {
            if !trimmed.starts_with(prefix) {
                return None;
            }
            if prefix
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                && trimmed[prefix.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return None;
            }
            if self.replace_line {
                Some(indent_utf16)
            } else {
                Some(indent_utf16 + prefix.encode_utf16().count() as u32)
            }
        } else if self.replace_line {
            Some(indent_utf16)
        } else {
            None
        };

        let collapsed_text = non_empty(&self.collapsed_text).map(String::from);
        if start_column.is_none() && collapsed_text.is_none() {
            return None;
        }
        Some((start_column, collapsed_text))
    }

    fn match_external_display(
        &self,
        kind: Option<&str>,
        start_line_text: &str,
    ) -> Option<(Option<u32>, Option<String>)> {
        let has_prefix = self.prefix.as_deref().is_some_and(|s| !s.is_empty());
        if self.is_region_detector() && !has_prefix {
            return None;
        }
        if let Some(expected_kind) = non_empty(&self.kind) {
            let actual = kind.map(str::trim)?;
            if !actual.eq_ignore_ascii_case(expected_kind) {
                return None;
            }
        }
        self.compute_display(start_line_text)
    }
}

#[derive(Debug, Clone)]
struct DetectedRegion {
    start_line: u32,
    end_line: u32,
    kind: Option<String>,
    owner_rule: Option<usize>,
    explicit: bool,
}

const MAX_ANALYZED_LINES: usize = 20_000;
const MAX_FOLD_REGIONS: usize = 4_096;

/// Computes language-agnostic indentation-based fold regions and vertical indent guides.
pub fn analyze_structure(source: &str, tab_size: usize) -> StructureAnalysis {
    analyze_structure_with_rules(source, tab_size, None, &[])
}

/// Computes fold regions and vertical indentation guides by combining plugin-declared
/// `[[folding]]` rules, `language-configuration.json` `folding.markers`/`offSide`, and
/// language-agnostic indentation fallback.
pub fn analyze_structure_with_rules(
    source: &str,
    tab_size: usize,
    lang_ctx: Option<&LanguageFoldingContext>,
    rules: &[FoldingRuleSpec],
) -> StructureAnalysis {
    let tab_size = tab_size.max(1);
    let lines: Vec<&str> = source
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if lines.len() < 2 || lines.len() > MAX_ANALYZED_LINES {
        return StructureAnalysis::default();
    }

    let mut regions: BTreeMap<u32, DetectedRegion> = BTreeMap::new();
    let mut opaque_lines = vec![false; lines.len()];
    let mut opaque_interior = vec![false; lines.len()];

    // Pass 1a: Symmetric opaque fence rules (e.g. Markdown ``` / ~~~ code blocks)
    for (rule_idx, rule) in rules.iter().enumerate() {
        let Some(pattern) = non_empty(&rule.fence) else {
            continue;
        };
        let Ok(re) = Regex::new(pattern) else {
            tracing::warn!("invalid folding fence regex `{pattern}`");
            continue;
        };
        scan_fence_rule(
            &lines,
            &re,
            rule,
            rule_idx,
            &mut opaque_lines,
            &mut opaque_interior,
            &mut regions,
        );
    }

    // Pass 1b: Opaque paired start/end rules (e.g. /* ... */, <!-- ... -->, """ ... """)
    for (rule_idx, rule) in rules.iter().enumerate() {
        if !rule.opaque {
            continue;
        }
        let (Some(start_pat), Some(end_pat)) = (non_empty(&rule.start), non_empty(&rule.end))
        else {
            continue;
        };
        scan_marker_rule(
            &lines,
            start_pat,
            end_pat,
            rule.nested,
            rule.include_end.unwrap_or(true),
            true,
            rule.kind.as_deref(),
            Some(rule_idx),
            &mut opaque_lines,
            &mut opaque_interior,
            &mut regions,
        );
    }

    // Pass 2: Non-opaque paired start/end rules from `[[folding]]` and `language-configuration.json`
    for (rule_idx, rule) in rules.iter().enumerate() {
        if rule.opaque {
            continue;
        }
        let (Some(start_pat), Some(end_pat)) = (non_empty(&rule.start), non_empty(&rule.end))
        else {
            continue;
        };
        scan_marker_rule(
            &lines,
            start_pat,
            end_pat,
            rule.nested,
            rule.include_end.unwrap_or(true),
            false,
            rule.kind.as_deref(),
            Some(rule_idx),
            &mut opaque_lines,
            &mut opaque_interior,
            &mut regions,
        );
    }
    if let Some(ctx) = lang_ctx
        && let (Some(start_pat), Some(end_pat)) =
            (non_empty(&ctx.start_marker), non_empty(&ctx.end_marker))
    {
        scan_marker_rule(
            &lines,
            start_pat,
            end_pat,
            Some(true),
            true,
            false,
            Some("region"),
            None,
            &mut opaque_lines,
            &mut opaque_interior,
            &mut regions,
        );
    }

    // Pass 3: Hierarchical section / heading rules (e.g. Markdown #..######, INI [section])
    for (rule_idx, rule) in rules.iter().enumerate() {
        let Some(pattern) = non_empty(&rule.section) else {
            continue;
        };
        let Ok(re) = Regex::new(pattern) else {
            tracing::warn!("invalid folding section regex `{pattern}`");
            continue;
        };
        scan_section_rule(&lines, &re, rule, rule_idx, &opaque_lines, &mut regions);
    }

    // Pass 4: Consecutive line group rules (e.g. use, #include, import, ///, //, #)
    for (rule_idx, rule) in rules.iter().enumerate() {
        let Some(pattern) = non_empty(&rule.group) else {
            continue;
        };
        let Ok(re) = Regex::new(pattern) else {
            tracing::warn!("invalid folding group regex `{pattern}`");
            continue;
        };
        scan_group_rule(&lines, &re, rule, rule_idx, &opaque_lines, &mut regions);
    }

    // Pass 5: Balanced delimiter rules scanned with string/comment awareness
    let delim_rules: Vec<(usize, &FoldingRuleSpec, &str, &str)> = rules
        .iter()
        .enumerate()
        .filter_map(|(idx, r)| {
            let (open, close) = r.delimiters.as_ref()?;
            if open.is_empty() || close.is_empty() {
                None
            } else {
                Some((idx, r, open.as_str(), close.as_str()))
            }
        })
        .collect();
    if !delim_rules.is_empty() {
        scan_delimiter_rules(&lines, lang_ctx, &delim_rules, &opaque_interior, &mut regions);
    }

    // Pass 6: Language-agnostic indentation fallback + vertical indent guides
    let off_side = lang_ctx.is_some_and(|c| c.off_side);
    let (indent_regions, indent_guides) =
        analyze_indentation(&lines, tab_size, off_side, &opaque_lines);
    for r in indent_regions {
        insert_region(&mut regions, r);
    }

    // Pass 7: Materialize `FoldRegion`s with collapsed display customization
    let fold_regions: Vec<FoldRegion> = regions
        .into_values()
        .take(MAX_FOLD_REGIONS)
        .map(|det| {
            let mut region = FoldRegion::new(det.start_line, det.end_line).with_tail_hidden();
            if let Some(start_line_text) = lines.get(det.start_line as usize) {
                if let Some(owner_idx) = det.owner_rule
                    && let Some(owner) = rules.get(owner_idx)
                    && let Some((col, text)) = owner.compute_display(start_line_text)
                {
                    region.start_column = col;
                    region.collapsed_text = text;
                }
                if region.start_column.is_none() || region.collapsed_text.is_none() {
                    for rule in rules {
                        if let Some((col, text)) =
                            rule.match_external_display(det.kind.as_deref(), start_line_text)
                        {
                            if region.start_column.is_none() {
                                region.start_column = col;
                            }
                            if region.collapsed_text.is_none() {
                                region.collapsed_text = text;
                            }
                            if region.start_column.is_some() && region.collapsed_text.is_some() {
                                break;
                            }
                        }
                    }
                }
            }
            region
        })
        .collect();

    StructureAnalysis {
        fold_regions,
        indent_guides,
    }
}

fn non_empty(opt: &Option<String>) -> Option<&str> {
    opt.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn insert_region(regions: &mut BTreeMap<u32, DetectedRegion>, candidate: DetectedRegion) {
    if candidate.end_line <= candidate.start_line {
        return;
    }
    match regions.get_mut(&candidate.start_line) {
        None => {
            if regions.len() < MAX_FOLD_REGIONS {
                regions.insert(candidate.start_line, candidate);
            }
        }
        Some(existing) => {
            // Explicit plugin rules always override fallback indentation regions.
            if !existing.explicit && candidate.explicit {
                *existing = candidate;
            } else if existing.explicit
                && candidate.explicit
                && existing.owner_rule == candidate.owner_rule
                && candidate.end_line > existing.end_line
            {
                // Same rule opening multiple nested blocks on one line (e.g. `foo({`): keep outermost.
                *existing = candidate;
            }
        }
    }
}

fn scan_fence_rule(
    lines: &[&str],
    re: &Regex,
    rule: &FoldingRuleSpec,
    rule_idx: usize,
    opaque_lines: &mut [bool],
    opaque_interior: &mut [bool],
    regions: &mut BTreeMap<u32, DetectedRegion>,
) {
    let mut open: Option<(usize, char, usize)> = None;
    let mut last_non_blank = 0usize;

    for (idx, line) in lines.iter().enumerate() {
        if !line.trim().is_empty() {
            last_non_blank = idx;
        }
        if let Some((start_line, fence_ch, fence_len)) = open {
            let trimmed = line.trim_start_matches([' ', '\t']);
            let run_len = trimmed.chars().take_while(|&c| c == fence_ch).count();
            if run_len >= fence_len && trimmed[fence_ch.len_utf8() * run_len..].trim().is_empty() {
                let end_line = if rule.include_end.unwrap_or(true) {
                    idx
                } else {
                    idx.saturating_sub(1)
                };
                if end_line > start_line {
                    insert_region(
                        regions,
                        DetectedRegion {
                            start_line: start_line as u32,
                            end_line: end_line as u32,
                            kind: rule.kind.clone().or_else(|| Some("region".to_string())),
                            owner_rule: Some(rule_idx),
                            explicit: true,
                        },
                    );
                }
                for flag in &mut opaque_lines[start_line..=idx] {
                    *flag = true;
                }
                if idx > start_line + 1 {
                    for flag in &mut opaque_interior[(start_line + 1)..idx] {
                        *flag = true;
                    }
                }
                open = None;
            }
            continue;
        }

        if opaque_lines[idx] {
            continue;
        }
        if let Ok(Some(caps)) = re.captures(line)
            && let Some(m) = caps.get(1)
        {
            let marker = m.as_str();
            if let Some(ch) = marker.chars().next() {
                let len = marker.chars().count();
                open = Some((idx, ch, len));
            }
        }
    }

    // Unclosed fence extends through EOF (matches CommonMark & prevents bogus inner folds while editing).
    if let Some((start_line, _, _)) = open {
        let end_line = last_non_blank.max(start_line);
        if end_line > start_line {
            insert_region(
                regions,
                DetectedRegion {
                    start_line: start_line as u32,
                    end_line: end_line as u32,
                    kind: rule.kind.clone().or_else(|| Some("region".to_string())),
                    owner_rule: Some(rule_idx),
                    explicit: true,
                },
            );
            for flag in &mut opaque_lines[start_line..=end_line] {
                *flag = true;
            }
            if end_line > start_line {
                for flag in &mut opaque_interior[(start_line + 1)..=end_line] {
                    *flag = true;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_marker_rule(
    lines: &[&str],
    start_pat: &str,
    end_pat: &str,
    nested_opt: Option<bool>,
    include_end: bool,
    opaque: bool,
    kind: Option<&str>,
    owner_rule: Option<usize>,
    opaque_lines: &mut [bool],
    opaque_interior: &mut [bool],
    regions: &mut BTreeMap<u32, DetectedRegion>,
) {
    let Ok(start_re) = Regex::new(start_pat) else {
        tracing::warn!("invalid folding start regex `{start_pat}`");
        return;
    };
    let Ok(end_re) = Regex::new(end_pat) else {
        tracing::warn!("invalid folding end regex `{end_pat}`");
        return;
    };

    let symmetric = start_pat == end_pat;
    let nested = nested_opt.unwrap_or(!symmetric);
    let mut stack: Vec<usize> = Vec::new();

    for (idx, line) in lines.iter().enumerate() {
        if opaque_lines[idx] && stack.is_empty() {
            continue;
        }
        if symmetric {
            let count = start_re.find_iter(line).filter_map(Result::ok).count();
            if count % 2 == 1 {
                if let Some(open_line) = stack.pop() {
                    emit_marker_pair(
                        open_line,
                        idx,
                        include_end,
                        opaque,
                        kind,
                        owner_rule,
                        opaque_lines,
                        opaque_interior,
                        regions,
                    );
                } else {
                    stack.push(idx);
                }
            }
            continue;
        }

        let start_match = start_re.find(line).ok().flatten();
        if let Some(m) = start_match {
            let remainder = &line[m.end()..];
            if end_re.is_match(remainder).unwrap_or(false) {
                // Single-line open+close (e.g. `/* inline */` or `<!-- note -->`): no fold.
                continue;
            }
            if nested || stack.is_empty() {
                stack.push(idx);
            }
        } else if !stack.is_empty()
            && end_re.is_match(line).unwrap_or(false)
            && let Some(open_line) = stack.pop()
        {
            emit_marker_pair(
                open_line,
                idx,
                include_end,
                opaque,
                kind,
                owner_rule,
                opaque_lines,
                opaque_interior,
                regions,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_marker_pair(
    open_line: usize,
    close_line: usize,
    include_end: bool,
    opaque: bool,
    kind: Option<&str>,
    owner_rule: Option<usize>,
    opaque_lines: &mut [bool],
    opaque_interior: &mut [bool],
    regions: &mut BTreeMap<u32, DetectedRegion>,
) {
    let end_line = if include_end {
        close_line
    } else {
        close_line.saturating_sub(1)
    };
    if end_line > open_line {
        insert_region(
            regions,
            DetectedRegion {
                start_line: open_line as u32,
                end_line: end_line as u32,
                kind: kind.map(String::from),
                owner_rule,
                explicit: true,
            },
        );
    }
    if opaque && close_line > open_line {
        for flag in &mut opaque_lines[open_line..=close_line] {
            *flag = true;
        }
        if close_line > open_line + 1 {
            for flag in &mut opaque_interior[(open_line + 1)..close_line] {
                *flag = true;
            }
        }
    }
}

fn scan_section_rule(
    lines: &[&str],
    re: &Regex,
    rule: &FoldingRuleSpec,
    rule_idx: usize,
    opaque_lines: &[bool],
    regions: &mut BTreeMap<u32, DetectedRegion>,
) {
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut last_non_blank = 0usize;

    for (idx, line) in lines.iter().enumerate() {
        let is_non_blank = !line.trim().is_empty();
        if !opaque_lines[idx]
            && let Ok(Some(caps)) = re.captures(line)
        {
            let level = caps
                .get(1)
                .map(|m| m.as_str().chars().count().max(1))
                .unwrap_or(1);
            while let Some(&(_, top_level)) = stack.last() {
                if top_level >= level {
                    let (start_line, _) = stack.pop().unwrap();
                    if last_non_blank > start_line {
                        insert_region(
                            regions,
                            DetectedRegion {
                                start_line: start_line as u32,
                                end_line: last_non_blank as u32,
                                kind: rule.kind.clone().or_else(|| Some("region".to_string())),
                                owner_rule: Some(rule_idx),
                                explicit: true,
                            },
                        );
                    }
                } else {
                    break;
                }
            }
            stack.push((idx, level));
        }
        if is_non_blank {
            last_non_blank = idx;
        }
    }

    while let Some((start_line, _)) = stack.pop() {
        if last_non_blank > start_line {
            insert_region(
                regions,
                DetectedRegion {
                    start_line: start_line as u32,
                    end_line: last_non_blank as u32,
                    kind: rule.kind.clone().or_else(|| Some("region".to_string())),
                    owner_rule: Some(rule_idx),
                    explicit: true,
                },
            );
        }
    }
}

fn scan_group_rule(
    lines: &[&str],
    re: &Regex,
    rule: &FoldingRuleSpec,
    rule_idx: usize,
    opaque_lines: &[bool],
    regions: &mut BTreeMap<u32, DetectedRegion>,
) {
    let min_lines = rule.min_lines.unwrap_or(2).max(2);
    let mut run_start: Option<usize> = None;
    let mut run_end = 0usize;

    for (idx, line) in lines.iter().enumerate() {
        let matched = !opaque_lines[idx] && re.is_match(line).unwrap_or(false);
        if matched {
            if run_start.is_none() {
                run_start = Some(idx);
            }
            run_end = idx;
        } else if let Some(start) = run_start.take()
            && run_end - start + 1 >= min_lines
        {
            insert_region(
                regions,
                DetectedRegion {
                    start_line: start as u32,
                    end_line: run_end as u32,
                    kind: rule.kind.clone(),
                    owner_rule: Some(rule_idx),
                    explicit: true,
                },
            );
        }
    }

    if let Some(start) = run_start
        && run_end - start + 1 >= min_lines
    {
        insert_region(
            regions,
            DetectedRegion {
                start_line: start as u32,
                end_line: run_end as u32,
                kind: rule.kind.clone(),
                owner_rule: Some(rule_idx),
                explicit: true,
            },
        );
    }
}

fn scan_delimiter_rules(
    lines: &[&str],
    lang_ctx: Option<&LanguageFoldingContext>,
    delim_rules: &[(usize, &FoldingRuleSpec, &str, &str)],
    opaque_interior: &[bool],
    regions: &mut BTreeMap<u32, DetectedRegion>,
) {
    let line_comment = lang_ctx
        .and_then(|c| c.line_comment.as_deref())
        .filter(|s| !s.is_empty());
    let block_comment = lang_ctx
        .and_then(|c| c.block_comment.as_ref())
        .filter(|(o, c)| !o.is_empty() && !c.is_empty())
        .map(|(o, c)| (o.as_str(), c.as_str()));
    let single_quote_strings = lang_ctx.is_some_and(|c| c.single_quote_strings);
    let backtick_strings = lang_ctx.is_some_and(|c| c.backtick_strings);

    let mut stacks: Vec<Vec<usize>> = vec![Vec::new(); delim_rules.len()];
    let mut in_block_comment = false;
    let mut in_backtick = false;

    for (line_idx, line) in lines.iter().enumerate() {
        if opaque_interior[line_idx] {
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0usize;
        let mut in_double_quote = false;
        let mut in_single_quote = false;

        while i < bytes.len() {
            let rest = &line[i..];

            if in_block_comment {
                if let Some((_, bc_close)) = block_comment
                    && rest.starts_with(bc_close)
                {
                    in_block_comment = false;
                    i += bc_close.len();
                    continue;
                }
                i += next_char_len(rest);
                continue;
            }

            if in_backtick {
                if bytes[i] == b'`' {
                    in_backtick = false;
                    i += 1;
                } else {
                    i += next_char_len(rest);
                }
                continue;
            }

            if in_double_quote {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 1 + next_char_len(&line[(i + 1)..]);
                    continue;
                }
                if bytes[i] == b'"' {
                    in_double_quote = false;
                    i += 1;
                } else {
                    i += next_char_len(rest);
                }
                continue;
            }

            if in_single_quote {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 1 + next_char_len(&line[(i + 1)..]);
                    continue;
                }
                if bytes[i] == b'\'' {
                    in_single_quote = false;
                    i += 1;
                } else {
                    i += next_char_len(rest);
                }
                continue;
            }

            if let Some(lc) = line_comment
                && rest.starts_with(lc)
            {
                break;
            }

            if let Some((bc_open, _)) = block_comment
                && rest.starts_with(bc_open)
            {
                in_block_comment = true;
                i += bc_open.len();
                continue;
            }

            if bytes[i] == b'"' {
                in_double_quote = true;
                i += 1;
                continue;
            }

            if backtick_strings && bytes[i] == b'`' {
                in_backtick = true;
                i += 1;
                continue;
            }

            if bytes[i] == b'\'' {
                if single_quote_strings {
                    in_single_quote = true;
                    i += 1;
                    continue;
                }
                // Even in languages where `'` is not a general string delimiter (e.g. lifetimes),
                // skip short single-char literals like `'{'` or `'\''` without eating lifetimes.
                if let Some(skip_len) = short_char_literal_len(rest) {
                    i += skip_len;
                    continue;
                }
            }

            let mut matched_token = false;
            for (slot, &(rule_idx, rule, open, close)) in delim_rules.iter().enumerate() {
                if token_matches_at(line, i, open) {
                    stacks[slot].push(line_idx);
                    i += open.len();
                    matched_token = true;
                    break;
                }
                if token_matches_at(line, i, close) {
                    if let Some(open_line) = stacks[slot].pop()
                        && line_idx > open_line
                    {
                        let include_end = rule.include_end.unwrap_or(false);
                        let end_line = if include_end {
                            line_idx
                        } else {
                            line_idx.saturating_sub(1)
                        };
                        if end_line > open_line {
                            insert_region(
                                regions,
                                DetectedRegion {
                                    start_line: open_line as u32,
                                    end_line: end_line as u32,
                                    kind: rule.kind.clone(),
                                    owner_rule: Some(rule_idx),
                                    explicit: true,
                                },
                            );
                        }
                    }
                    i += close.len();
                    matched_token = true;
                    break;
                }
            }

            if !matched_token {
                i += next_char_len(rest);
            }
        }
    }
}

fn next_char_len(s: &str) -> usize {
    s.chars().next().map_or(1, char::len_utf8)
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn token_matches_at(line: &str, byte_idx: usize, token: &str) -> bool {
    let rest = &line[byte_idx..];
    if !rest.starts_with(token) {
        return false;
    }
    if token.chars().next().is_some_and(is_ident_char)
        && byte_idx > 0
        && line[..byte_idx].chars().next_back().is_some_and(is_ident_char)
    {
        return false;
    }
    if token.chars().last().is_some_and(is_ident_char)
        && rest[token.len()..].chars().next().is_some_and(is_ident_char)
    {
        return false;
    }
    true
}

/// Detects short character literals (`'x'`, `'\''`, `'\n'`) so `'{'` never unbalances braces
/// while lifetime annotations (`'a`, `'static`) remain untouched.
fn short_char_literal_len(rest: &str) -> Option<usize> {
    let mut chars = rest.chars();
    if chars.next()? != '\'' {
        return None;
    }
    let first = chars.next()?;
    if first == '\'' {
        return None;
    }
    if first == '\\' {
        let escaped = chars.next()?;
        if chars.next() == Some('\'') {
            return Some(1 + 1 + escaped.len_utf8() + 1);
        }
        return None;
    }
    if chars.next() == Some('\'') {
        return Some(1 + first.len_utf8() + 1);
    }
    None
}

fn analyze_indentation(
    lines: &[&str],
    tab_size: usize,
    off_side: bool,
    opaque_lines: &[bool],
) -> (Vec<DetectedRegion>, Vec<IndentGuide>) {
    let mut fold_regions: Vec<DetectedRegion> = Vec::new();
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
                // `off_side = true` (Python/YAML) excludes trailing blank lines before the
                // dedent; `off_side = false` also trims blank lines for crisp collapsed blocks.
                let _ = off_side;
                let end_line = last_non_blank_seen;
                if end_line > top_line && fold_regions.len() < MAX_FOLD_REGIONS {
                    if !opaque_lines[top_line] {
                        fold_regions.push(DetectedRegion {
                            start_line: top_line as u32,
                            end_line: end_line as u32,
                            kind: None,
                            owner_rule: None,
                            explicit: false,
                        });
                    }
                    if end_line > top_line + 1 {
                        guides.push(IndentGuide {
                            start: TextPosition {
                                line: top_line as i32,
                                column: top_col as i32,
                            },
                            end: TextPosition {
                                line: end_line as i32,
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
            if !opaque_lines[top_line] {
                fold_regions.push(DetectedRegion {
                    start_line: top_line as u32,
                    end_line: last_non_blank_seen as u32,
                    kind: None,
                    owner_rule: None,
                    explicit: false,
                });
            }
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

    guides.sort_by_key(|g| (g.start.line, g.start.column, g.end.line));
    (fold_regions, guides)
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
