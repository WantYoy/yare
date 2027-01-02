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
    pub is_snippet: bool,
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

/// Decoded semantic highlight token returned by an LSP plugin (`textDocument/semanticTokens/full`).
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

#[derive(Debug, Clone)]
pub enum LspEvent {
    Diagnostics {
        uri: String,
        diagnostics: Vec<LspDiagnostic>,
    },
    Progress(LspProgress),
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

    let text_edit = v.get("textEdit").and_then(|te| {
        let range = parse_range(te.get("range").or_else(|| te.get("replace"))?)?;
        let raw = te.get("newText")?.as_str()?;
        let new_text = if is_snippet {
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

    Some(LspCompletionItem {
        label,
        kind,
        detail,
        documentation,
        insert_text,
        filter_text,
        sort_text,
        text_edit,
        is_snippet,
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

/// Decodes LSP 3.16+ relative 5-integer semantic tokens payload (`[deltaLine, deltaStart, len, type, mods]`).
pub fn decode_semantic_tokens(
    data: &[u64],
    legend: &LspSemanticTokensLegend,
) -> Vec<LspSemanticToken> {
    let mut out = Vec::with_capacity(data.len() / 5);
    let mut cur_line: u32 = 0;
    let mut cur_char: u32 = 0;

    for chunk in data.as_chunks::<5>().0 {
        let delta_line = chunk[0] as u32;
        let delta_start = chunk[1] as u32;
        let length = chunk[2] as u32;
        let type_idx = chunk[3] as usize;
        let mod_bits = chunk[4];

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
