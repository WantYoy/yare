use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 0-based UTF-16 position (matches both LSP spec and SweetEditor natively).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct LspPosition {
    pub line: u32,
    pub character: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LspRange {
    pub start: LspPosition,
    pub end: LspPosition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LspSeverity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

impl LspSeverity {
    pub fn from_u64(v: u64) -> Self {
        match v {
            1 => Self::Error,
            2 => Self::Warning,
            3 => Self::Information,
            _ => Self::Hint,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspDiagnosticRelated {
    pub location: LspLocation,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspDiagnostic {
    pub range: LspRange,
    pub severity: LspSeverity,
    pub code: Option<String>,
    pub source: Option<String>,
    pub message: String,
    pub related: Vec<LspDiagnosticRelated>,
}

/// Negotiated `TextDocumentSyncKind` from server `initialize` capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspTextDocumentSyncKind {
    None = 0,
    Full = 1,
    Incremental = 2,
}

/// Single `TextDocumentContentChangeEvent` sent in `textDocument/didChange`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspContentChange {
    /// `Some(range)` for incremental UTF-16 delta sync; `None` for full-document replacement.
    pub range: Option<LspRange>,
    pub text: String,
}

impl LspContentChange {
    pub fn incremental(range: LspRange, text: impl Into<String>) -> Self {
        Self {
            range: Some(range),
            text: text.into(),
        }
    }

    pub fn full(text: impl Into<String>) -> Self {
        Self {
            range: None,
            text: text.into(),
        }
    }
}

/// File event kind for `workspace/didChangeWatchedFiles`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspFileChangeType {
    Created = 1,
    Changed = 2,
    Deleted = 3,
}

/// LSP `WorkspaceFolder` entry passed in `initialize.workspaceFolders` and
/// `workspace/didChangeWorkspaceFolders`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LspWorkspaceFolder {
    pub uri: String,
    pub name: String,
}

impl LspWorkspaceFolder {
    pub fn from_path(path: &str, is_remote: bool) -> Self {
        let uri = path_to_uri(path, is_remote);
        let name = path
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("workspace")
            .to_string();
        Self { uri, name }
    }
}

/// Stage of an LSP `$/progress` work-done notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspProgressKind {
    Begin,
    Report,
    End,
}

/// Decoded LSP `$/progress` work-done progress payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspProgress {
    pub token: String,
    pub kind: LspProgressKind,
    pub title: Option<String>,
    pub message: Option<String>,
    pub percentage: Option<u32>,
}

/// Result of an LSP 3.17 Pull Diagnostics (`textDocument/diagnostic`) request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspDocumentDiagnosticReport {
    Full {
        result_id: Option<String>,
        items: Vec<LspDiagnostic>,
    },
    Unchanged {
        result_id: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspTextEdit {
    pub range: LspRange,
    pub new_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspCompletionItem {
    pub label: String,
    pub kind: Option<u32>,
    pub detail: Option<String>,
    pub documentation: Option<String>,
    pub insert_text: String,
    pub filter_text: String,
    pub sort_text: String,
    pub text_edit: Option<LspTextEdit>,
    pub additional_text_edits: Vec<LspTextEdit>,
    pub is_snippet: bool,
    /// Raw VS Code snippet template (`$1`, `${1:name}`, `$0`) retained for SweetEditor LinkedEditing.
    pub raw_snippet: Option<String>,
    /// Optional raw JSON item retained for lazy `completionItem/resolve` (e.g. auto-imports).
    pub raw_item: Option<Value>,
}

impl LspCompletionItem {
    /// Short VS Code-style kind tag for the completion popup.
    pub fn kind_badge(&self) -> &'static str {
        match self.kind.unwrap_or(0) {
            1 => "txt",
            2 => "mth",
            3 => "fn",
            4 => "new",
            5 => "fld",
            6 => "var",
            7 => "cls",
            8 => "ifc",
            9 => "mod",
            10 => "prp",
            11 => "uni",
            12 => "val",
            13 => "enm",
            14 => "kw",
            15 => "snp",
            16 => "clr",
            17 => "fil",
            18 => "ref",
            19 => "dir",
            20 => "mem",
            21 => "cst",
            22 => "str",
            23 => "evt",
            24 => "op",
            25 => "typ",
            _ => "sym",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspHover {
    pub contents: String,
    pub range: Option<LspRange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspLocation {
    pub uri: String,
    pub range: LspRange,
}

/// Semantic code folding range returned by an LSP plugin (`textDocument/foldingRange`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspFoldingRange {
    pub start_line: u32,
    /// Optional 0-based UTF-16 character offset on `start_line` where the folded range begins.
    pub start_character: Option<u32>,
    pub end_line: u32,
    /// Optional 0-based UTF-16 character offset on `end_line` where the folded range ends.
    pub end_character: Option<u32>,
    /// Standard LSP kind: `"comment"`, `"imports"`, `"region"`, or plugin-defined.
    pub kind: Option<String>,
    /// Optional LSP 3.17 collapsed placeholder text (e.g. `"import ..."` or `"{ ... }"`).
    pub collapsed_text: Option<String>,
}

/// Legend advertised by an LSP server's `semanticTokensProvider`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LspSemanticTokensLegend {
    pub token_types: Vec<String>,
    pub token_modifiers: Vec<String>,
}

/// Decoded semantic highlight token returned by an LSP plugin (`textDocument/semanticTokens/*`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspSemanticToken {
    pub line: u32,
    /// 0-based UTF-16 code unit offset on `line`.
    pub start_char: u32,
    /// Length in UTF-16 code units.
    pub length: u32,
    pub token_type: String,
    pub modifiers: Vec<String>,
}

/// Single splice edit returned by `textDocument/semanticTokens/full/delta`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspSemanticTokensEdit {
    pub start: u32,
    pub delete_count: u32,
    pub data: Vec<u32>,
}

/// Response from `textDocument/semanticTokens/full/delta` (server may reply with either delta edits or a full refresh).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspSemanticTokensDeltaResponse {
    Full {
        result_id: Option<String>,
        data: Vec<u32>,
    },
    Delta {
        result_id: Option<String>,
        edits: Vec<LspSemanticTokensEdit>,
    },
}

/// Server-initiated workspace refresh notification kind (`workspace/*/refresh`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspRefreshKind {
    SemanticTokens,
    InlayHints,
    CodeLens,
    Diagnostics,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LspColor {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

impl LspColor {
    pub fn to_argb(&self) -> i32 {
        let a = (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        let r = (self.red.clamp(0.0, 1.0) * 255.0).round() as u32;
        let g = (self.green.clamp(0.0, 1.0) * 255.0).round() as u32;
        let b = (self.blue.clamp(0.0, 1.0) * 255.0).round() as u32;
        ((a << 24) | (r << 16) | (g << 8) | b) as i32
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LspColorInfo {
    pub range: LspRange,
    pub color: LspColor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspCallHierarchyItem {
    pub name: String,
    pub kind: u32,
    pub detail: Option<String>,
    pub uri: String,
    pub range: LspRange,
    pub selection_range: LspRange,
    /// Raw LSP JSON object passed back into `callHierarchy/incomingCalls` and `outgoingCalls`.
    pub raw_item: Value,
}

impl LspCallHierarchyItem {
    pub fn kind_badge(&self) -> &'static str {
        symbol_kind_badge(self.kind)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspCallHierarchyCall {
    pub item: LspCallHierarchyItem,
    pub from_ranges: Vec<LspRange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspInlayHintKind {
    Type = 1,
    Parameter = 2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspInlayHint {
    pub position: LspPosition,
    pub label: String,
    pub kind: Option<LspInlayHintKind>,
    pub padding_left: bool,
    pub padding_right: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspDocumentHighlightKind {
    Text = 1,
    Read = 2,
    Write = 3,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspDocumentHighlight {
    pub range: LspRange,
    pub kind: LspDocumentHighlightKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspParameterLabel {
    Simple(String),
    Offsets(u32, u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspParameterInfo {
    pub label: LspParameterLabel,
    pub documentation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspSignatureInfo {
    pub label: String,
    pub documentation: Option<String>,
    pub parameters: Vec<LspParameterInfo>,
    pub active_parameter: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspSignatureHelp {
    pub signatures: Vec<LspSignatureInfo>,
    pub active_signature: usize,
    pub active_parameter: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LspWorkspaceEdit {
    /// Ordered list of `(file_uri, bottom_to_top_sorted_edits)`.
    pub changes: Vec<(String, Vec<LspTextEdit>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspCodeAction {
    pub title: String,
    pub kind: Option<String>,
    pub is_preferred: bool,
    pub edit: Option<LspWorkspaceEdit>,
    /// Retained raw JSON when `edit` is not yet populated so `codeAction/resolve` can fetch it.
    pub raw_action: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspPrepareRename {
    pub range: LspRange,
    pub placeholder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspDocumentSymbol {
    pub name: String,
    pub detail: Option<String>,
    pub kind: u32,
    pub range: LspRange,
    pub selection_range: LspRange,
    pub container_name: Option<String>,
    pub depth: usize,
}

impl LspDocumentSymbol {
    pub fn kind_badge(&self) -> &'static str {
        symbol_kind_badge(self.kind)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspWorkspaceSymbol {
    pub name: String,
    pub kind: u32,
    pub container_name: Option<String>,
    pub location: LspLocation,
}

impl LspWorkspaceSymbol {
    pub fn kind_badge(&self) -> &'static str {
        symbol_kind_badge(self.kind)
    }
}

fn symbol_kind_badge(kind: u32) -> &'static str {
    match kind {
        2 => "mod",
        3 => "ns",
        4 => "pkg",
        5 => "cls",
        6 => "mth",
        7 => "prp",
        8 => "fld",
        9 => "new",
        10 => "enm",
        11 => "ifc",
        12 => "fn",
        13 => "var",
        14 => "cst",
        22 => "mem",
        23 => "str",
        24 => "evt",
        25 => "op",
        26 => "typ",
        _ => "sym",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspDocumentLink {
    pub range: LspRange,
    pub target: Option<String>,
    pub tooltip: Option<String>,
    pub raw_link: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspCodeLens {
    pub range: LspRange,
    pub title: Option<String>,
    pub command: Option<String>,
    pub arguments: Vec<Value>,
    pub raw_lens: Option<Value>,
}

#[derive(Debug, Clone)]
pub enum LspEvent {
    Diagnostics {
        uri: String,
        diagnostics: Vec<LspDiagnostic>,
    },
    Progress(LspProgress),
    ApplyEdit(LspWorkspaceEdit),
    Refresh(LspRefreshKind),
    LogMessage(String),
    Exited(Option<u32>),
}

/// Converts a local or remote filesystem path to a standards-compliant `file://` URI.
pub fn path_to_uri(path: &str, is_remote: bool) -> String {
    let normalized = if !is_remote && path.contains('\\') {
        path.replace('\\', "/")
    } else {
        path.to_string()
    };

    let prefixed = if normalized.starts_with('/') {
        normalized
    } else {
        // Windows drive paths like `C:/Users/dev/main.rs` become `/C:/Users/dev/main.rs`
        format!("/{normalized}")
    };

    let mut out = String::from("file://");
    for b in prefixed.bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':');
        if keep {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Converts a `file://` URI back to a local or remote path string.
pub fn uri_to_path(uri: &str, is_remote: bool) -> String {
    let stripped = uri
        .strip_prefix("file://localhost")
        .or_else(|| uri.strip_prefix("file://"))
        .unwrap_or(uri);

    let decoded = percent_decode(stripped);
    // Strip leading `/` before Windows drive letter (e.g. `/C:/foo` -> `C:/foo`)
    let bytes = decoded.as_bytes();
    let trimmed = if !is_remote
        && bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
    {
        &decoded[1..]
    } else {
        decoded.as_str()
    };

    if !is_remote && cfg!(windows) {
        trimmed.replace('/', "\\")
    } else {
        trimmed.to_string()
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Strips LSP snippet placeholders (`$0`, `$1`, `${1:default}`) into plain editable text.
pub fn strip_snippet_placeholders(snippet: &str) -> String {
    let bytes = snippet.as_bytes();
    let mut out = String::with_capacity(snippet.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if matches!(next, b'$' | b'}' | b'\\') {
                out.push(next as char);
                i += 2;
                continue;
            }
        }
        if bytes[i] == b'$' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                // `${1:default}` or `${1|a,b|}` or `${1}`
                let mut depth = 1usize;
                let mut j = i + 2;
                while j < bytes.len() && depth > 0 {
                    if bytes[j] == b'\\' && j + 1 < bytes.len() {
                        j += 2;
                        continue;
                    }
                    if bytes[j] == b'{' {
                        depth += 1;
                    } else if bytes[j] == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    j += 1;
                }
                if depth == 0 {
                    let inner = &snippet[i + 2..j];
                    if let Some((_, default_val)) = inner.split_once(':') {
                        out.push_str(&strip_snippet_placeholders(default_val));
                    } else if let Some((_, choices)) = inner.split_once('|')
                        && let Some(first) = choices.trim_end_matches('|').split(',').next()
                    {
                        out.push_str(first);
                    }
                    i = j + 1;
                    continue;
                }
            } else if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
                i += 2;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                continue;
            }
        }
        let ch = snippet[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn parse_range(v: &Value) -> Option<LspRange> {
    let start = v.get("start")?;
    let end = v.get("end")?;
    Some(LspRange {
        start: LspPosition {
            line: start.get("line")?.as_u64()? as u32,
            character: start.get("character")?.as_u64()? as u32,
        },
        end: LspPosition {
            line: end.get("line")?.as_u64()? as u32,
            character: end.get("character")?.as_u64()? as u32,
        },
    })
}

pub(crate) fn parse_diagnostic(v: &Value) -> Option<LspDiagnostic> {
    let range = parse_range(v.get("range")?)?;
    let severity = v
        .get("severity")
        .and_then(Value::as_u64)
        .map(LspSeverity::from_u64)
        .unwrap_or(LspSeverity::Error);
    let code = v.get("code").and_then(|c| {
        c.as_str()
            .map(String::from)
            .or_else(|| c.as_i64().map(|n| n.to_string()))
    });
    let source = v.get("source").and_then(Value::as_str).map(String::from);
    let message = v.get("message")?.as_str()?.to_string();
    let related = v
        .get("relatedInformation")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|rel| {
                    let loc = rel.get("location")?;
                    let uri = loc.get("uri")?.as_str()?.to_string();
                    let rel_range = parse_range(loc.get("range")?)?;
                    let rel_msg = rel.get("message")?.as_str()?.to_string();
                    Some(LspDiagnosticRelated {
                        location: LspLocation {
                            uri,
                            range: rel_range,
                        },
                        message: rel_msg,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(LspDiagnostic {
        range,
        severity,
        code,
        source,
        message,
        related,
    })
}

pub(crate) fn parse_progress(params: &Value) -> Option<LspProgress> {
    let token = params.get("token").and_then(|t| {
        t.as_str()
            .map(String::from)
            .or_else(|| t.as_i64().map(|n| n.to_string()))
    })?;
    let value = params.get("value")?;
    let kind = match value.get("kind").and_then(Value::as_str)? {
        "begin" => LspProgressKind::Begin,
        "report" => LspProgressKind::Report,
        "end" => LspProgressKind::End,
        _ => return None,
    };
    let title = value
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let percentage = value
        .get("percentage")
        .and_then(Value::as_u64)
        .map(|p| (p.min(100)) as u32);
    Some(LspProgress {
        token,
        kind,
        title,
        message,
        percentage,
    })
}

pub(crate) fn parse_document_diagnostic_report(val: &Value) -> Option<LspDocumentDiagnosticReport> {
    let kind = val.get("kind").and_then(Value::as_str)?;
    let result_id = val
        .get("resultId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);
    match kind {
        "full" => {
            let items = val
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(parse_diagnostic).collect())
                .unwrap_or_default();
            Some(LspDocumentDiagnosticReport::Full { result_id, items })
        }
        "unchanged" => Some(LspDocumentDiagnosticReport::Unchanged { result_id }),
        _ => None,
    }
}

pub(crate) fn extract_markup_text(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        return Some(s.to_string());
    }
    if let Some(obj) = v.as_object()
        && let Some(val) = obj.get("value").and_then(Value::as_str)
    {
        return Some(val.to_string());
    }
    if let Some(arr) = v.as_array() {
        let parts: Vec<String> = arr.iter().filter_map(extract_markup_text).collect();
        if !parts.is_empty() {
            return Some(parts.join("\n\n"));
        }
    }
    None
}

pub(crate) fn parse_completion_item(v: &Value) -> Option<LspCompletionItem> {
    let label = v.get("label")?.as_str()?.to_string();
    let kind = v.get("kind").and_then(Value::as_u64).map(|k| k as u32);
    let detail = v.get("detail").and_then(Value::as_str).map(String::from);
    let documentation = v.get("documentation").and_then(extract_markup_text);
    let is_snippet = v
        .get("insertTextFormat")
        .and_then(Value::as_u64)
        .is_some_and(|fmt| fmt == 2);

    let mut raw_snippet: Option<String> = None;
    let text_edit = v.get("textEdit").and_then(|te| {
        let range = parse_range(te.get("range").or_else(|| te.get("replace"))?)?;
        let raw = te.get("newText")?.as_str()?;
        let new_text = if is_snippet {
            raw_snippet = Some(raw.to_string());
            strip_snippet_placeholders(raw)
        } else {
            raw.to_string()
        };
        Some(LspTextEdit { range, new_text })
    });

    let raw_insert = v
        .get("insertText")
        .and_then(Value::as_str)
        .unwrap_or(&label);
    let insert_text = if is_snippet {
        if raw_snippet.is_none() {
            raw_snippet = Some(raw_insert.to_string());
        }
        strip_snippet_placeholders(raw_insert)
    } else {
        raw_insert.to_string()
    };

    let filter_text = v
        .get("filterText")
        .and_then(Value::as_str)
        .unwrap_or(&label)
        .to_string();
    let sort_text = v
        .get("sortText")
        .and_then(Value::as_str)
        .unwrap_or(&label)
        .to_string();

    let additional_text_edits = v
        .get("additionalTextEdits")
        .and_then(Value::as_array)
        .map(|arr| {
            let mut edits: Vec<LspTextEdit> = arr.iter().filter_map(parse_text_edit).collect();
            sort_text_edits_descending(&mut edits);
            edits
        })
        .unwrap_or_default();

    Some(LspCompletionItem {
        label,
        kind,
        detail,
        documentation,
        insert_text,
        filter_text,
        sort_text,
        text_edit,
        additional_text_edits,
        is_snippet,
        raw_snippet,
        raw_item: None,
    })
}

pub(crate) fn sort_text_edits_descending(edits: &mut [LspTextEdit]) {
    edits.sort_by(|a, b| {
        b.range
            .start
            .cmp(&a.range.start)
            .then_with(|| b.range.end.cmp(&a.range.end))
    });
}

/// Applies UTF-16 `LspTextEdit`s cleanly to an in-memory UTF-8 document string.
/// Used for applying `WorkspaceEdit`s to unopened local or remote files without local disk caches.
pub fn apply_text_edits_to_string(source: &str, edits: &[LspTextEdit]) -> String {
    if edits.is_empty() {
        return source.to_string();
    }
    let mut sorted = edits.to_vec();
    sort_text_edits_descending(&mut sorted);

    let mut text = source.to_string();
    for edit in &sorted {
        let start_byte = utf16_pos_to_byte_offset(&text, edit.range.start);
        let end_byte = utf16_pos_to_byte_offset(&text, edit.range.end).max(start_byte);
        text.replace_range(start_byte..end_byte, &edit.new_text);
    }
    text
}

fn utf16_pos_to_byte_offset(text: &str, pos: LspPosition) -> usize {
    let mut line_idx = 0u32;
    let mut line_start = 0usize;
    let bytes = text.as_bytes();
    while line_idx < pos.line && line_start < bytes.len() {
        if let Some(rel) = bytes[line_start..].iter().position(|&b| b == b'\n') {
            line_start += rel + 1;
            line_idx += 1;
        } else {
            return bytes.len();
        }
    }
    if line_idx < pos.line {
        return bytes.len();
    }
    let line_end = bytes[line_start..]
        .iter()
        .position(|&b| b == b'\n')
        .map(|rel| line_start + rel)
        .unwrap_or(bytes.len());
    let line_end_no_cr = if line_end > line_start && bytes[line_end - 1] == b'\r' {
        line_end - 1
    } else {
        line_end
    };
    let line_str = &text[line_start..line_end_no_cr];
    let mut acc_u16 = 0u32;
    for (byte_rel, ch) in line_str.char_indices() {
        if acc_u16 >= pos.character {
            return line_start + byte_rel;
        }
        acc_u16 += ch.len_utf16() as u32;
    }
    line_end_no_cr
}

pub(crate) fn parse_inlay_hint(v: &Value) -> Option<LspInlayHint> {
    let pos_val = v.get("position")?;
    let position = LspPosition {
        line: pos_val.get("line")?.as_u64()? as u32,
        character: pos_val.get("character")?.as_u64()? as u32,
    };
    let label = match v.get("label")? {
        Value::String(s) => s.clone(),
        Value::Array(parts) => {
            let mut out = String::new();
            for p in parts {
                if let Some(s) = p.get("value").and_then(Value::as_str) {
                    out.push_str(s);
                }
            }
            out
        }
        _ => return None,
    };
    if label.is_empty() {
        return None;
    }
    let kind = match v.get("kind").and_then(Value::as_u64) {
        Some(1) => Some(LspInlayHintKind::Type),
        Some(2) => Some(LspInlayHintKind::Parameter),
        _ => None,
    };
    let padding_left = v
        .get("paddingLeft")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let padding_right = v
        .get("paddingRight")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(LspInlayHint {
        position,
        label,
        kind,
        padding_left,
        padding_right,
    })
}

pub(crate) fn parse_document_highlight(v: &Value) -> Option<LspDocumentHighlight> {
    let range = parse_range(v.get("range")?)?;
    let kind = match v.get("kind").and_then(Value::as_u64) {
        Some(2) => LspDocumentHighlightKind::Read,
        Some(3) => LspDocumentHighlightKind::Write,
        _ => LspDocumentHighlightKind::Text,
    };
    Some(LspDocumentHighlight { range, kind })
}

pub(crate) fn parse_signature_help(v: &Value) -> Option<LspSignatureHelp> {
    let sigs_arr = v.get("signatures")?.as_array()?;
    let mut signatures = Vec::with_capacity(sigs_arr.len());
    for s in sigs_arr {
        let Some(label) = s.get("label").and_then(Value::as_str) else {
            continue;
        };
        let documentation = s.get("documentation").and_then(extract_markup_text);
        let active_parameter = s
            .get("activeParameter")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let parameters = s
            .get("parameters")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        let lbl = match p.get("label")? {
                            Value::String(st) => LspParameterLabel::Simple(st.clone()),
                            Value::Array(pair) if pair.len() == 2 => LspParameterLabel::Offsets(
                                pair[0].as_u64()? as u32,
                                pair[1].as_u64()? as u32,
                            ),
                            _ => return None,
                        };
                        let doc = p.get("documentation").and_then(extract_markup_text);
                        Some(LspParameterInfo {
                            label: lbl,
                            documentation: doc,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        signatures.push(LspSignatureInfo {
            label: label.to_string(),
            documentation,
            parameters,
            active_parameter,
        });
    }
    if signatures.is_empty() {
        return None;
    }
    let active_signature = v
        .get("activeSignature")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).min(signatures.len() - 1))
        .unwrap_or(0);
    let active_parameter = signatures[active_signature]
        .active_parameter
        .or_else(|| {
            v.get("activeParameter")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
        })
        .unwrap_or(0);
    Some(LspSignatureHelp {
        signatures,
        active_signature,
        active_parameter,
    })
}

pub(crate) fn parse_workspace_edit(v: &Value) -> Option<LspWorkspaceEdit> {
    fn push_edits(
        by_uri: &mut Vec<(String, Vec<LspTextEdit>)>,
        uri: String,
        mut edits: Vec<LspTextEdit>,
    ) {
        if edits.is_empty() {
            return;
        }
        if let Some((_, existing)) = by_uri.iter_mut().find(|(u, _)| u == &uri) {
            existing.append(&mut edits);
        } else {
            by_uri.push((uri, edits));
        }
    }

    let mut by_uri: Vec<(String, Vec<LspTextEdit>)> = Vec::new();
    if let Some(doc_changes) = v.get("documentChanges").and_then(Value::as_array) {
        for entry in doc_changes {
            if let Some(td) = entry.get("textDocument")
                && let Some(uri) = td.get("uri").and_then(Value::as_str)
                && let Some(edits_arr) = entry.get("edits").and_then(Value::as_array)
            {
                let edits: Vec<LspTextEdit> =
                    edits_arr.iter().filter_map(parse_text_edit).collect();
                push_edits(&mut by_uri, uri.to_string(), edits);
            }
        }
    }
    if by_uri.is_empty()
        && let Some(changes_obj) = v.get("changes").and_then(Value::as_object)
    {
        for (uri, edits_val) in changes_obj {
            if let Some(arr) = edits_val.as_array() {
                let edits: Vec<LspTextEdit> = arr.iter().filter_map(parse_text_edit).collect();
                push_edits(&mut by_uri, uri.clone(), edits);
            }
        }
    }

    if by_uri.is_empty() {
        return None;
    }
    for (_, edits) in &mut by_uri {
        sort_text_edits_descending(edits);
    }
    Some(LspWorkspaceEdit { changes: by_uri })
}

pub(crate) fn parse_code_action(v: &Value) -> Option<LspCodeAction> {
    // Ignore bare `Command` entries without `edit` or resolve payload
    let title = v.get("title")?.as_str()?.trim().to_string();
    if title.is_empty() {
        return None;
    }
    let kind = v.get("kind").and_then(Value::as_str).map(String::from);
    let is_preferred = v
        .get("isPreferred")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let edit = v.get("edit").and_then(parse_workspace_edit);
    let has_data = v.get("data").is_some();
    if edit.is_none() && !has_data {
        return None;
    }
    let raw_action = if edit.is_none() { Some(v.clone()) } else { None };
    Some(LspCodeAction {
        title,
        kind,
        is_preferred,
        edit,
        raw_action,
    })
}

pub(crate) fn parse_prepare_rename(v: &Value) -> Option<LspPrepareRename> {
    if v.is_null() {
        return None;
    }
    if let Some(range) = v.get("range").and_then(parse_range) {
        let placeholder = v
            .get("placeholder")
            .and_then(Value::as_str)
            .map(String::from);
        return Some(LspPrepareRename { range, placeholder });
    }
    // Plain `Range` response
    parse_range(v).map(|range| LspPrepareRename {
        range,
        placeholder: None,
    })
}

pub(crate) fn parse_document_symbols(v: &Value) -> Vec<LspDocumentSymbol> {
    fn flatten_hierarchical(
        items: &[Value],
        container: Option<&str>,
        depth: usize,
        out: &mut Vec<LspDocumentSymbol>,
    ) {
        for item in items {
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                continue;
            };
            let kind = item.get("kind").and_then(Value::as_u64).unwrap_or(0) as u32;
            let detail = item
                .get("detail")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if let Some(range) = item.get("range").and_then(parse_range) {
                let selection_range = item
                    .get("selectionRange")
                    .and_then(parse_range)
                    .unwrap_or(range);
                out.push(LspDocumentSymbol {
                    name: name.to_string(),
                    detail,
                    kind,
                    range,
                    selection_range,
                    container_name: container.map(String::from),
                    depth,
                });
                if let Some(children) = item.get("children").and_then(Value::as_array) {
                    flatten_hierarchical(children, Some(name), depth + 1, out);
                }
            } else if let Some(loc) = item.get("location")
                && let Some(range) = loc.get("range").and_then(parse_range)
            {
                // Flat `SymbolInformation`
                let container_name = item
                    .get("containerName")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                out.push(LspDocumentSymbol {
                    name: name.to_string(),
                    detail,
                    kind,
                    range,
                    selection_range: range,
                    container_name,
                    depth: 0,
                });
            }
        }
    }

    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    flatten_hierarchical(arr, None, 0, &mut out);
    out
}

pub(crate) fn parse_workspace_symbols(v: &Value) -> Vec<LspWorkspaceSymbol> {
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_string();
            let kind = item.get("kind").and_then(Value::as_u64).unwrap_or(0) as u32;
            let container_name = item
                .get("containerName")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let loc = item.get("location")?;
            let uri = loc.get("uri")?.as_str()?.to_string();
            let range = loc
                .get("range")
                .and_then(parse_range)
                .unwrap_or_default();
            Some(LspWorkspaceSymbol {
                name,
                kind,
                container_name,
                location: LspLocation { uri, range },
            })
        })
        .collect()
}

pub(crate) fn parse_document_link(v: &Value) -> Option<LspDocumentLink> {
    let range = parse_range(v.get("range")?)?;
    let target = v
        .get("target")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let tooltip = v
        .get("tooltip")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let raw_link = if target.is_none() {
        Some(v.clone())
    } else {
        None
    };
    Some(LspDocumentLink {
        range,
        target,
        tooltip,
        raw_link,
    })
}

pub(crate) fn parse_code_lens(v: &Value) -> Option<LspCodeLens> {
    let range = parse_range(v.get("range")?)?;
    let cmd_obj = v.get("command");
    let title = cmd_obj
        .and_then(|c| c.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let command = cmd_obj
        .and_then(|c| c.get("command"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let arguments = cmd_obj
        .and_then(|c| c.get("arguments"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let raw_lens = if title.is_none() {
        Some(v.clone())
    } else {
        None
    };
    Some(LspCodeLens {
        range,
        title,
        command,
        arguments,
        raw_lens,
    })
}

pub(crate) fn parse_text_edit(v: &Value) -> Option<LspTextEdit> {
    Some(LspTextEdit {
        range: parse_range(v.get("range")?)?,
        new_text: v.get("newText")?.as_str()?.to_string(),
    })
}

pub(crate) fn parse_locations(v: &Value) -> Vec<LspLocation> {
    let parse_one = |item: &Value| -> Option<LspLocation> {
        if let Some(uri) = item.get("uri").and_then(Value::as_str) {
            let range = parse_range(item.get("range")?)?;
            return Some(LspLocation {
                uri: uri.to_string(),
                range,
            });
        }
        // LocationLink
        if let Some(uri) = item.get("targetUri").and_then(Value::as_str) {
            let range = parse_range(
                item.get("targetSelectionRange")
                    .or_else(|| item.get("targetRange"))?,
            )?;
            return Some(LspLocation {
                uri: uri.to_string(),
                range,
            });
        }
        None
    };

    if let Some(arr) = v.as_array() {
        arr.iter().filter_map(parse_one).collect()
    } else if let Some(single) = parse_one(v) {
        vec![single]
    } else {
        Vec::new()
    }
}

pub(crate) fn parse_folding_range(v: &Value) -> Option<LspFoldingRange> {
    let start_line = v.get("startLine")?.as_u64()? as u32;
    let end_line = v.get("endLine")?.as_u64()? as u32;
    if end_line <= start_line {
        return None;
    }
    let start_character = v.get("startCharacter").and_then(Value::as_u64).map(|n| n as u32);
    let end_character = v.get("endCharacter").and_then(Value::as_u64).map(|n| n as u32);
    let kind = v.get("kind").and_then(Value::as_str).map(String::from);
    let collapsed_text = v
        .get("collapsedText")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Some(LspFoldingRange {
        start_line,
        start_character,
        end_line,
        end_character,
        kind,
        collapsed_text,
    })
}

/// Applies LSP `SemanticTokensEdit` patches to a cached raw relative token buffer in-place.
/// Edits are applied from highest `start` offset downward so earlier indices remain valid.
pub fn apply_semantic_tokens_edits(data: &mut Vec<u32>, edits: &[LspSemanticTokensEdit]) {
    if edits.is_empty() {
        return;
    }
    let mut order: Vec<usize> = (0..edits.len()).collect();
    order.sort_by(|&a, &b| edits[b].start.cmp(&edits[a].start));
    for idx in order {
        let edit = &edits[idx];
        let start = (edit.start as usize).min(data.len());
        let end = start.saturating_add(edit.delete_count as usize).min(data.len());
        data.splice(start..end, edit.data.iter().copied());
    }
}

/// Decodes LSP 3.16+ relative 5-integer semantic tokens payload (`[deltaLine, deltaStart, len, type, mods]`).
pub fn decode_semantic_tokens(
    data: &[u64],
    legend: &LspSemanticTokensLegend,
) -> Vec<LspSemanticToken> {
    let u32_buf: Vec<u32> = data.iter().map(|&n| n as u32).collect();
    decode_semantic_tokens_u32(&u32_buf, legend)
}

/// Decodes LSP 3.16+ relative 5-integer `u32` semantic tokens payload directly without extra allocation.
pub fn decode_semantic_tokens_u32(
    data: &[u32],
    legend: &LspSemanticTokensLegend,
) -> Vec<LspSemanticToken> {
    let mut out = Vec::with_capacity(data.len() / 5);
    let mut cur_line: u32 = 0;
    let mut cur_char: u32 = 0;

    for chunk in data.as_chunks::<5>().0 {
        let delta_line = chunk[0];
        let delta_start = chunk[1];
        let length = chunk[2];
        let type_idx = chunk[3] as usize;
        let mod_bits = chunk[4] as u64;

        if delta_line > 0 {
            cur_line = cur_line.saturating_add(delta_line);
            cur_char = delta_start;
        } else {
            cur_char = cur_char.saturating_add(delta_start);
        }

        if length == 0 {
            continue;
        }
        let Some(token_type) = legend.token_types.get(type_idx) else {
            continue;
        };

        let mut modifiers = Vec::new();
        for (bit_idx, name) in legend.token_modifiers.iter().enumerate() {
            if bit_idx < 64 && (mod_bits & (1u64 << bit_idx)) != 0 {
                modifiers.push(name.clone());
            }
        }

        out.push(LspSemanticToken {
            line: cur_line,
            start_char: cur_char,
            length,
            token_type: token_type.clone(),
            modifiers,
        });
    }
    out
}

pub(crate) fn parse_semantic_tokens_delta(v: &Value) -> Option<LspSemanticTokensDeltaResponse> {
    if v.is_null() {
        return None;
    }
    let result_id = v.get("resultId").and_then(Value::as_str).map(String::from);
    if let Some(arr) = v.get("edits").and_then(Value::as_array) {
        let edits = arr
            .iter()
            .filter_map(|e| {
                let start = e.get("start")?.as_u64()? as u32;
                let delete_count = e.get("deleteCount")?.as_u64()? as u32;
                let data = e
                    .get("data")
                    .and_then(Value::as_array)
                    .map(|d| d.iter().filter_map(Value::as_u64).map(|n| n as u32).collect())
                    .unwrap_or_default();
                Some(LspSemanticTokensEdit {
                    start,
                    delete_count,
                    data,
                })
            })
            .collect();
        return Some(LspSemanticTokensDeltaResponse::Delta { result_id, edits });
    }
    let arr = v.get("data")?.as_array()?;
    let data = arr
        .iter()
        .filter_map(Value::as_u64)
        .map(|n| n as u32)
        .collect();
    Some(LspSemanticTokensDeltaResponse::Full { result_id, data })
}

pub(crate) fn parse_color_info(v: &Value) -> Option<LspColorInfo> {
    let range = parse_range(v.get("range")?)?;
    let c = v.get("color")?;
    let red = c.get("red")?.as_f64()? as f32;
    let green = c.get("green")?.as_f64()? as f32;
    let blue = c.get("blue")?.as_f64()? as f32;
    let alpha = c.get("alpha").and_then(Value::as_f64).unwrap_or(1.0) as f32;
    Some(LspColorInfo {
        range,
        color: LspColor {
            red,
            green,
            blue,
            alpha,
        },
    })
}

/// Flattens a nested LSP `SelectionRange` (`range -> parent -> parent ...`) from innermost to outermost.
pub(crate) fn parse_selection_range_chain(v: &Value) -> Vec<LspRange> {
    let mut out = Vec::new();
    let mut cur = Some(v);
    let mut depth = 0usize;
    while let Some(node) = cur
        && depth < 64
    {
        depth += 1;
        if let Some(r) = node.get("range").and_then(parse_range)
            && out.last() != Some(&r)
        {
            out.push(r);
        }
        cur = node.get("parent").filter(|p| !p.is_null());
    }
    out
}

pub(crate) fn parse_call_hierarchy_item(v: &Value) -> Option<LspCallHierarchyItem> {
    let name = v.get("name")?.as_str()?.to_string();
    let kind = v.get("kind").and_then(Value::as_u64).unwrap_or(12) as u32;
    let detail = v
        .get("detail")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let uri = v.get("uri")?.as_str()?.to_string();
    let range = parse_range(v.get("range")?)?;
    let selection_range = v
        .get("selectionRange")
        .and_then(parse_range)
        .unwrap_or(range);
    Some(LspCallHierarchyItem {
        name,
        kind,
        detail,
        uri,
        range,
        selection_range,
        raw_item: v.clone(),
    })
}

pub(crate) fn parse_incoming_call(v: &Value) -> Option<LspCallHierarchyCall> {
    let item = parse_call_hierarchy_item(v.get("from")?)?;
    let from_ranges = v
        .get("fromRanges")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_range).collect())
        .unwrap_or_default();
    Some(LspCallHierarchyCall { item, from_ranges })
}

pub(crate) fn parse_outgoing_call(v: &Value) -> Option<LspCallHierarchyCall> {
    let item = parse_call_hierarchy_item(v.get("to")?)?;
    let from_ranges = v
        .get("fromRanges")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_range).collect())
        .unwrap_or_default();
    Some(LspCallHierarchyCall { item, from_ranges })
}
