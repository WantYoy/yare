use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use sweeteditor::{
    FONT_STYLE_BOLD, FONT_STYLE_ITALIC, FONT_STYLE_NORMAL, FONT_STYLE_STRIKETHROUGH, StyleSpan,
    TextStyle,
};
use sweetline::{SweetLineEngine, SweetLineSession};
use syntect::parsing::{ParseState, ScopeStack, SyntaxDefinition, SyntaxSet, SyntaxSetBuilder};

use crate::theme::TokenPalette;
use crate::tm_convert::load_external_grammar;

/// Standard SweetLine semantic style names registered against the active theme palette.
const SWEETLINE_STANDARD_STYLES: &[&str] = &[
    "keyword",
    "control",
    "storage",
    "modifier",
    "string",
    "char",
    "number",
    "numeric",
    "boolean",
    "bool",
    "null",
    "nil",
    "builtin",
    "constant",
    "comment",
    "doc",
    "doccomment",
    "class",
    "type",
    "struct",
    "enum",
    "interface",
    "trait",
    "typedef",
    "method",
    "function",
    "func",
    "macro",
    "variable",
    "identifier",
    "parameter",
    "param",
    "property",
    "field",
    "member",
    "key",
    "namespace",
    "module",
    "package",
    "annotation",
    "attribute",
    "decorator",
    "preprocessor",
    "directive",
    "meta",
    "operator",
    "punctuation",
    "delimiter",
    "bracket",
    "tag",
    "lifetime",
    "label",
    "escape",
    "regexp",
    "regex",
    "heading",
    "title",
    "header",
    "section",
    "bold",
    "strong",
    "italic",
    "emphasis",
    "link",
    "url",
    "code",
    "raw",
    "inlinecode",
    "quote",
    "list",
    "error",
    "invalid",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GrammarBackend {
    TextMate,
    SweetLine,
}

/// External syntax grammar descriptor supplied dynamically from an installed `.vsix` or `.yare` plugin.
#[derive(Debug, Clone)]
pub struct ExternalGrammarSpec {
    /// Stable globally unique grammar identifier (`{plugin_id}::{engine}::{syntax_key}`).
    pub id: String,
    pub backend: GrammarBackend,
    pub language_id: Option<String>,
    /// TextMate `scopeName` or SweetLine JSON `"name"`.
    pub syntax_key: String,
    pub path: PathBuf,
    pub inline_style: bool,
    pub macros: Vec<String>,
    pub extensions: Vec<String>,
    pub filenames: Vec<String>,
}

struct TmEntry {
    scope_name: String,
    syntax_set: Arc<SyntaxSet>,
}

struct SlEntry {
    engine: Arc<SweetLineEngine>,
    syntax_name: String,
    style_id_offset: u32,
}

/// Dual-engine dynamic syntax highlighting engine (`SweetLine` C++17 + `TextMate` pure-Rust).
///
/// Starts completely empty (`0` built-in grammars). All grammars are loaded at runtime from
/// user-installed external `.yare` and `.vsix` plugins via `rebuild()`.
///
/// Supports multiple conflicting plugins targeting the exact same file extension or even the exact
/// same `scopeName` / SweetLine `"name"` without overwriting one another, so the user can choose
/// explicitly which highlight plugin to activate per file type.
pub struct SyntaxEngine {
    tm_entries: HashMap<String, TmEntry>,
    sl_entries: HashMap<String, SlEntry>,
    extra_text_styles: Vec<(u32, TextStyle)>,
}

impl Default for SyntaxEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntaxEngine {
    /// Creates an empty dual-engine syntax manager with ZERO built-in languages.
    pub fn new() -> Self {
        Self {
            tm_entries: HashMap::new(),
            sl_entries: HashMap::new(),
            extra_text_styles: Vec::new(),
        }
    }

    /// Rebuilds both TextMate and SweetLine compiled grammar pools from currently enabled external
    /// extensions and the active `TokenPalette`.
    pub fn rebuild(&mut self, specs: &[ExternalGrammarSpec], palette: &TokenPalette) -> Vec<String> {
        let mut warnings = Vec::new();
        self.tm_entries.clear();
        self.sl_entries.clear();
        self.extra_text_styles.clear();

        let tm_specs: Vec<&ExternalGrammarSpec> = specs
            .iter()
            .filter(|s| s.backend == GrammarBackend::TextMate)
            .collect();
        let sl_specs: Vec<&ExternalGrammarSpec> = specs
            .iter()
            .filter(|s| s.backend == GrammarBackend::SweetLine)
            .collect();

        self.rebuild_textmate(&tm_specs, &mut warnings);
        self.rebuild_sweetline(&sl_specs, palette, &mut warnings);

        warnings
    }

    fn rebuild_textmate(&mut self, specs: &[&ExternalGrammarSpec], warnings: &mut Vec<String>) {
        if specs.is_empty() {
            return;
        }

        // Load all TextMate definitions once, tracking scope collisions across competing plugins
        let mut loaded: Vec<(String, String, SyntaxDefinition)> = Vec::new();
        let mut scope_counts: HashMap<String, usize> = HashMap::new();

        for spec in specs {
            match load_external_grammar(&spec.path, &spec.extensions, Some(&spec.syntax_key)) {
                Ok(def) => {
                    let scope = def.scope.build_string();
                    *scope_counts.entry(scope.clone()).or_insert(0) += 1;
                    loaded.push((spec.id.clone(), scope, def));
                }
                Err(err) => {
                    let msg = format!("TextMate {}: {err:#}", spec.path.display());
                    tracing::warn!("skipping external grammar: {msg}");
                    warnings.push(msg);
                }
            }
        }

        // Shared SyntaxSet for all non-colliding grammars (supports cross-language embeds)
        let mut base_builder = SyntaxSetBuilder::new();
        for (_, scope, def) in &loaded {
            if scope_counts.get(scope).copied().unwrap_or(0) == 1 {
                base_builder.add(def.clone());
            }
        }
        let shared_set = Arc::new(base_builder.build());

        for (id, scope, def) in &loaded {
            if scope_counts.get(scope).copied().unwrap_or(0) == 1 {
                self.tm_entries.insert(
                    id.clone(),
                    TmEntry {
                        scope_name: scope.clone(),
                        syntax_set: Arc::clone(&shared_set),
                    },
                );
            } else {
                // Colliding scopeName across multiple competing `.vsix` plugins: build an isolated
                // SyntaxSet containing all non-colliding grammars + THIS specific plugin's grammar!
                let mut iso = SyntaxSetBuilder::new();
                for (_, other_scope, other_def) in &loaded {
                    if scope_counts.get(other_scope).copied().unwrap_or(0) == 1 {
                        iso.add(other_def.clone());
                    }
                }
                iso.add(def.clone());
                self.tm_entries.insert(
                    id.clone(),
                    TmEntry {
                        scope_name: scope.clone(),
                        syntax_set: Arc::new(iso.build()),
                    },
                );
            }
        }
    }

    fn rebuild_sweetline(
        &mut self,
        specs: &[&ExternalGrammarSpec],
        palette: &TokenPalette,
        warnings: &mut Vec<String>,
    ) {
        if specs.is_empty() {
            return;
        }

        let mut name_counts: HashMap<String, usize> = HashMap::new();
        let mut custom_styles: HashSet<String> = HashSet::new();
        for spec in specs {
            *name_counts
                .entry(spec.syntax_key.to_ascii_lowercase())
                .or_insert(0) += 1;
            collect_sweetline_style_names(&spec.path, &mut custom_styles);
        }

        let non_colliding: Vec<&ExternalGrammarSpec> = specs
            .iter()
            .copied()
            .filter(|s| {
                name_counts
                    .get(&s.syntax_key.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(0)
                    == 1
            })
            .collect();
        let colliding: Vec<&ExternalGrammarSpec> = specs
            .iter()
            .copied()
            .filter(|s| {
                name_counts
                    .get(&s.syntax_key.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(0)
                    > 1
            })
            .collect();

        let mut next_extra_style_id = palette.next_free_style_id();

        // 1. Shared SweetLineEngine for all non-colliding grammars (supports `importSyntax`!)
        if !non_colliding.is_empty()
            && let Ok(mut shared_engine) = build_configured_sweetline_engine(
                &non_colliding,
                palette,
                &custom_styles,
            )
        {
            let compiled = compile_sweetline_batch(&mut shared_engine, &non_colliding, warnings);
            let shared_arc = Arc::new(shared_engine);
            for spec in compiled {
                let offset = register_inline_palette(
                    &shared_arc,
                    spec,
                    &mut next_extra_style_id,
                    &mut self.extra_text_styles,
                );
                self.sl_entries.insert(
                    spec.id.clone(),
                    SlEntry {
                        engine: Arc::clone(&shared_arc),
                        syntax_name: spec.syntax_key.clone(),
                        style_id_offset: offset,
                    },
                );
            }
        }

        // 2. Isolated SweetLineEngine per colliding grammar (e.g. two plugins both defining `"rust"`)
        for spec in colliding {
            let mut batch: Vec<&ExternalGrammarSpec> = non_colliding.clone();
            batch.push(spec);
            let Ok(mut engine) = build_configured_sweetline_engine(&batch, palette, &custom_styles)
            else {
                continue;
            };
            let mut local_warns = Vec::new();
            let compiled = compile_sweetline_batch(&mut engine, &batch, &mut local_warns);
            if compiled.iter().any(|s| s.id == spec.id) {
                let arc = Arc::new(engine);
                let offset = register_inline_palette(
                    &arc,
                    spec,
                    &mut next_extra_style_id,
                    &mut self.extra_text_styles,
                );
                self.sl_entries.insert(
                    spec.id.clone(),
                    SlEntry {
                        engine: arc,
                        syntax_name: spec.syntax_key.clone(),
                        style_id_offset: offset,
                    },
                );
            } else {
                warnings.extend(local_warns);
            }
        }
    }

    pub fn loaded_grammar_count(&self) -> usize {
        self.tm_entries.len() + self.sl_entries.len()
    }

    /// Extra SweetEditor styles emitted by SweetLine grammars with `inline_style = true`.
    pub fn extra_text_styles(&self) -> &[(u32, TextStyle)] {
        &self.extra_text_styles
    }

    pub fn backend_for_grammar(&self, grammar_id: &str) -> Option<GrammarBackend> {
        if self.sl_entries.contains_key(grammar_id) {
            Some(GrammarBackend::SweetLine)
        } else if self.tm_entries.contains_key(grammar_id) {
            Some(GrammarBackend::TextMate)
        } else {
            None
        }
    }

    /// Creates a per-tab incremental `SweetLineSession` if `grammar_id` is a compiled SweetLine grammar.
    pub fn create_sweetline_session(
        &self,
        grammar_id: &str,
        uri: &str,
        initial_text: &str,
        tab_size: i32,
    ) -> Option<SweetLineSession> {
        let entry = self.sl_entries.get(grammar_id)?;
        entry
            .engine
            .create_session(
                &entry.syntax_name,
                uri,
                initial_text,
                tab_size,
                entry.style_id_offset,
            )
            .ok()
    }

    /// One-shot highlighting using the explicitly selected `grammar_id` (works for both SweetLine and TextMate).
    pub fn highlight_with_grammar(
        &self,
        grammar_id: &str,
        source: &str,
        palette: &TokenPalette,
    ) -> Vec<(u32, Vec<StyleSpan>)> {
        if let Some(sl) = self.sl_entries.get(grammar_id) {
            return match sl
                .engine
                .highlight_text(&sl.syntax_name, source, sl.style_id_offset)
            {
                Ok(lines) => lines
                    .into_iter()
                    .map(|(line_no, toks)| {
                        let spans = toks
                            .into_iter()
                            .map(|t| StyleSpan {
                                column: t.start,
                                length: t.length,
                                style_id: t.style_id,
                            })
                            .collect();
                        (line_no, spans)
                    })
                    .collect(),
                Err(err) => {
                    tracing::warn!("SweetLine highlight error for `{grammar_id}`: {err}");
                    Vec::new()
                }
            };
        }

        if let Some(tm) = self.tm_entries.get(grammar_id) {
            return highlight_textmate(&tm.syntax_set, &tm.scope_name, source, palette);
        }

        Vec::new()
    }
}

fn build_configured_sweetline_engine(
    specs: &[&ExternalGrammarSpec],
    palette: &TokenPalette,
    custom_styles: &HashSet<String>,
) -> sweetline::Result<SweetLineEngine> {
    let mut engine = SweetLineEngine::new()?;
    let mut defined_macros = HashSet::new();
    for spec in specs {
        for m in &spec.macros {
            let trimmed = m.trim();
            if !trimmed.is_empty() && defined_macros.insert(trimmed.to_string()) {
                let _ = engine.define_macro(trimmed);
            }
        }
    }

    // Bridge all standard SweetLine semantic style names + any custom style names from the
    // installed JSON grammars dynamically against the active theme's `TokenPalette`.
    let mut registered = HashSet::new();
    for &name in SWEETLINE_STANDARD_STYLES {
        if let Some(id) = palette.style_id_for_sweetline_style(name)
            && registered.insert(name.to_string())
        {
            let _ = engine.register_style(name, id as i32);
        }
    }
    for name in custom_styles {
        if !registered.contains(name)
            && let Some(id) = palette.style_id_for_sweetline_style(name)
            && registered.insert(name.clone())
        {
            let _ = engine.register_style(name, id as i32);
        }
    }
    Ok(engine)
}

/// Multi-pass compiler so SweetLine grammars using `importSyntax` compile cleanly in dependency order.
fn compile_sweetline_batch<'a>(
    engine: &mut SweetLineEngine,
    specs: &[&'a ExternalGrammarSpec],
    warnings: &mut Vec<String>,
) -> Vec<&'a ExternalGrammarSpec> {
    let mut pending: Vec<&'a ExternalGrammarSpec> = specs.to_vec();
    let mut compiled: Vec<&'a ExternalGrammarSpec> = Vec::new();
    let mut last_errors: HashMap<String, String> = HashMap::new();

    for _pass in 0..=pending.len().min(8) {
        if pending.is_empty() {
            break;
        }
        let mut next_pending = Vec::new();
        let mut progressed = false;

        for spec in pending {
            match engine.compile_file(&spec.path, spec.inline_style) {
                Ok(()) => {
                    compiled.push(spec);
                    last_errors.remove(&spec.id);
                    progressed = true;
                }
                Err(err) => {
                    last_errors.insert(spec.id.clone(), format!("SweetLine {}: {err}", spec.path.display()));
                    next_pending.push(spec);
                }
            }
        }
        pending = next_pending;
        if !progressed {
            break;
        }
    }

    for spec in pending {
        if let Some(msg) = last_errors.remove(&spec.id) {
            tracing::warn!("skipping external SweetLine grammar: {msg}");
            warnings.push(msg);
        }
    }
    compiled
}

fn register_inline_palette(
    engine: &SweetLineEngine,
    spec: &ExternalGrammarSpec,
    next_style_id: &mut u32,
    extra_styles: &mut Vec<(u32, TextStyle)>,
) -> u32 {
    if !spec.inline_style {
        return 0;
    }
    let Ok((inline_styles, has_inline)) = engine.get_palette(&spec.syntax_key) else {
        return 0;
    };
    if !has_inline || inline_styles.is_empty() {
        return 0;
    }
    // SweetLine inline style IDs are 1-based indices into `inline_styles` (index 0 = unstyled or 1-based)
    let offset = *next_style_id;
    for (idx, st) in inline_styles.iter().enumerate() {
        let mut font_style = FONT_STYLE_NORMAL;
        if st.bold {
            font_style |= FONT_STYLE_BOLD;
        }
        if st.italic {
            font_style |= FONT_STYLE_ITALIC;
        }
        if st.strikethrough {
            font_style |= FONT_STYLE_STRIKETHROUGH;
        }
        let sid = offset + idx as u32;
        extra_styles.push((
            sid,
            TextStyle {
                color: st.foreground,
                background_color: st.background,
                font_style,
            },
        ));
    }
    *next_style_id = offset + inline_styles.len() as u32 + 1;
    offset
}

fn collect_sweetline_style_names(path: &Path, out: &mut HashSet<String>) {
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    walk_json_styles(&val, out);
}

fn walk_json_styles(val: &Value, out: &mut HashSet<String>) {
    match val {
        Value::Object(map) => {
            if let Some(Value::String(s)) = map.get("style")
                && !s.trim().is_empty()
            {
                out.insert(s.trim().to_string());
            }
            if let Some(Value::Array(arr)) = map.get("styles") {
                for item in arr {
                    if let Value::String(s) = item
                        && !s.trim().is_empty()
                    {
                        out.insert(s.trim().to_string());
                    }
                }
            }
            for v in map.values() {
                walk_json_styles(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                walk_json_styles(v, out);
            }
        }
        _ => {}
    }
}

fn highlight_textmate(
    syntax_set: &SyntaxSet,
    scope_name: &str,
    source: &str,
    palette: &TokenPalette,
) -> Vec<(u32, Vec<StyleSpan>)> {
    let Ok(scope) = scope_name.parse::<syntect::parsing::Scope>() else {
        return Vec::new();
    };
    let Some(syntax_ref) = syntax_set.find_syntax_by_scope(scope) else {
        return Vec::new();
    };

    let mut parse_state = ParseState::new(syntax_ref);
    let mut scope_stack = ScopeStack::new();
    let mut result: Vec<(u32, Vec<StyleSpan>)> = Vec::new();
    const MAX_HIGHLIGHT_LINES: usize = 25_000;

    for (line_idx, raw_line) in source.split('\n').take(MAX_HIGHLIGHT_LINES).enumerate() {
        let line_no_cr = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let mut line_with_nl = String::with_capacity(line_no_cr.len() + 1);
        line_with_nl.push_str(line_no_cr);
        line_with_nl.push('\n');

        let Ok(ops) = parse_state.parse_line(&line_with_nl, syntax_set) else {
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
                    push_merged_span(&mut spans, prev_u16, seg_u16, style_id);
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
                push_merged_span(&mut spans, prev_u16, seg_u16, style_id);
            }
        }

        if !spans.is_empty() {
            result.push((line_idx as u32, spans));
        }
    }

    result
}

fn push_merged_span(spans: &mut Vec<StyleSpan>, col: u32, len: u32, style_id: u32) {
    if let Some(last) = spans.last_mut()
        && last.style_id == style_id
        && last.column + last.length == col
    {
        last.length += len;
    } else {
        spans.push(StyleSpan {
            column: col,
            length: len,
            style_id,
        });
    }
}
