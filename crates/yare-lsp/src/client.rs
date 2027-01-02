use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc, oneshot};
use yare_remote::StdioEvent;

use crate::framing::{LspFrameDecoder, encode_lsp_message};
use crate::transport::LspTransport;
use crate::types::{
    LspCompletionItem, LspContentChange, LspDocumentDiagnosticReport, LspEvent, LspFileChangeType,
    LspFoldingRange, LspHover, LspLocation, LspRange, LspSemanticToken, LspSemanticTokensLegend,
    LspTextDocumentSyncKind, LspTextEdit, decode_semantic_tokens, extract_markup_text,
    parse_completion_item, parse_diagnostic, parse_document_diagnostic_report, parse_folding_range,
    parse_locations, parse_progress, parse_range, parse_text_edit,
};

type PendingMap = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value>>>>>;

/// Universal asynchronous Language Server Protocol (LSP 3.17) JSON-RPC 2.0 client.
pub struct LspClient {
    server_name: String,
    stdin_tx: mpsc::UnboundedSender<Vec<u8>>,
    pending: PendingMap,
    next_id: AtomicI64,
    trigger_chars: Vec<String>,
    sync_kind: LspTextDocumentSyncKind,
    save_include_text: bool,
    supports_formatting: bool,
    supports_range_formatting: bool,
    supports_folding_range: bool,
    supports_pull_diagnostics: bool,
    diagnostic_identifier: Option<String>,
    semantic_tokens_legend: Option<LspSemanticTokensLegend>,
    _closer: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl LspClient {
    /// Starts an LSP client on top of `transport` and completes the `initialize` -> `initialized` handshake.
    pub async fn start(
        mut transport: LspTransport,
        root_uri: &str,
        server_name: String,
        initialization_options: Option<Value>,
        extra_trigger_chars: Vec<String>,
        event_tx: mpsc::UnboundedSender<LspEvent>,
    ) -> Result<Arc<Self>> {
        let stdin_tx = transport.stdin_tx.clone();
        let mut stdout_rx = {
            let (_dummy_tx, dummy_rx) = mpsc::unbounded_channel();
            std::mem::replace(&mut transport.stdout_rx, dummy_rx)
        };
        let closer: Box<dyn FnOnce() + Send> = Box::new(move || {
            transport.close();
        });

        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let pending_reader = Arc::clone(&pending);
        let reply_tx = stdin_tx.clone();
        let events_reader = event_tx.clone();
        let recent_stderr: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let stderr_reader = Arc::clone(&recent_stderr);

        tokio::spawn(async move {
            let mut decoder = LspFrameDecoder::default();
            while let Some(ev) = stdout_rx.recv().await {
                match ev {
                    StdioEvent::Stdout(chunk) => {
                        decoder.push(&chunk);
                        loop {
                            match decoder.next_message() {
                                Ok(Some(msg)) => {
                                    handle_incoming_message(
                                        msg,
                                        &pending_reader,
                                        &reply_tx,
                                        &events_reader,
                                    )
                                    .await;
                                }
                                Ok(None) => break,
                                Err(err) => {
                                    tracing::debug!("LSP frame decode warning: {err:#}");
                                    break;
                                }
                            }
                        }
                    }
                    StdioEvent::Stderr(chunk) => {
                        let s = String::from_utf8_lossy(&chunk).trim().to_string();
                        if !s.is_empty() {
                            tracing::debug!("LSP stderr: {s}");
                            let mut guard = stderr_reader.lock().await;
                            for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
                                if guard.len() >= 4 {
                                    guard.remove(0);
                                }
                                guard.push(line.to_string());
                            }
                        }
                    }
                    StdioEvent::Exited(code) => {
                        let _ = events_reader.send(LspEvent::Exited(code));
                        break;
                    }
                }
            }

            // Fail any remaining in-flight requests cleanly when the server terminates
            let stderr_tail = {
                let guard = stderr_reader.lock().await;
                if guard.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", guard.join(" | "))
                }
            };
            for (_, tx) in pending_reader.lock().await.drain() {
                let _ = tx.send(Err(anyhow!("LSP server closed{stderr_tail}")));
            }
        });

        let mut client = Self {
            server_name,
            stdin_tx,
            pending,
            next_id: AtomicI64::new(1),
            trigger_chars: vec![".".to_string(), ":".to_string()],
            sync_kind: LspTextDocumentSyncKind::Full,
            save_include_text: false,
            supports_formatting: true,
            supports_range_formatting: false,
            supports_folding_range: false,
            supports_pull_diagnostics: false,
            diagnostic_identifier: None,
            semantic_tokens_legend: None,
            _closer: Mutex::new(Some(closer)),
        };

        let mut init_params = json!({
            "processId": std::process::id(),
            "clientInfo": {
                "name": "yare",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "rootUri": root_uri,
            "workspaceFolders": [{
                "uri": root_uri,
                "name": root_uri.rsplit('/').next().unwrap_or("workspace"),
            }],
            "capabilities": {
                "general": {
                    "positionEncodings": ["utf-16"]
                },
                "textDocument": {
                    "synchronization": {
                        "dynamicRegistration": false,
                        "willSave": false,
                        "willSaveWaitUntil": false,
                        "didSave": true
                    },
                    "completion": {
                        "dynamicRegistration": false,
                        "completionItem": {
                            "snippetSupport": true,
                            "documentationFormat": ["plaintext", "markdown"],
                            "insertReplaceSupport": true
                        }
                    },
                    "hover": {
                        "dynamicRegistration": false,
                        "contentFormat": ["plaintext", "markdown"]
                    },
                    "definition": {
                        "dynamicRegistration": false,
                        "linkSupport": true
                    },
                    "formatting": {
                        "dynamicRegistration": false
                    },
                    "rangeFormatting": {
                        "dynamicRegistration": false
                    },
                    "foldingRange": {
                        "dynamicRegistration": false,
                        "lineFoldingOnly": true,
                        "foldingRangeKind": {
                            "valueSet": ["comment", "imports", "region"]
                        },
                        "foldingRange": {
                            "collapsedText": true
                        }
                    },
                    "diagnostic": {
                        "dynamicRegistration": false,
                        "relatedDocumentSupport": false
                    },
                    "semanticTokens": {
                        "dynamicRegistration": false,
                        "requests": {
                            "range": false,
                            "full": { "delta": false }
                        },
                        "tokenTypes": [
                            "namespace", "type", "class", "enum", "interface", "struct",
                            "typeParameter", "parameter", "variable", "property", "enumMember",
                            "event", "function", "method", "macro", "keyword", "modifier",
                            "comment", "string", "number", "regexp", "operator", "decorator"
                        ],
                        "tokenModifiers": [
                            "declaration", "definition", "readonly", "static", "deprecated",
                            "abstract", "async", "modification", "documentation", "defaultLibrary"
                        ],
                        "formats": ["relative"],
                        "overlappingTokenSupport": false,
                        "multilineTokenSupport": false
                    },
                    "publishDiagnostics": {
                        "relatedInformation": true
                    }
                },
                "window": {
                    "workDoneProgress": true
                },
                "workspace": {
                    "workspaceFolders": true,
                    "configuration": true,
                    "didChangeWatchedFiles": {
                        "dynamicRegistration": true,
                        "relativePatternSupport": true
                    }
                }
            }
        });
        if let Some(opts) = initialization_options
            && let Some(obj) = init_params.as_object_mut()
        {
            obj.insert("initializationOptions".to_string(), opts);
        }

        let init_res = client
            .request_with_timeout("initialize", init_params, Duration::from_secs(20))
            .await
            .context("LSP initialize handshake failed")?;

        if let Some(caps) = init_res.get("capabilities") {
            if let Some(sync_cap) = caps.get("textDocumentSync") {
                let change_kind = sync_cap
                    .as_u64()
                    .or_else(|| sync_cap.get("change").and_then(Value::as_u64));
                client.sync_kind = match change_kind {
                    Some(0) => LspTextDocumentSyncKind::None,
                    Some(2) => LspTextDocumentSyncKind::Incremental,
                    _ => LspTextDocumentSyncKind::Full,
                };
                if let Some(save_cap) = sync_cap.get("save") {
                    client.save_include_text = save_cap
                        .get("includeText")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                }
            }
            if let Some(chars) = caps
                .get("completionProvider")
                .and_then(|c| c.get("triggerCharacters"))
                .and_then(Value::as_array)
            {
                let parsed: Vec<String> = chars
                    .iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect();
                if !parsed.is_empty() {
                    client.trigger_chars = parsed;
                }
            }
            if let Some(fmt_cap) = caps.get("documentFormattingProvider") {
                client.supports_formatting =
                    !fmt_cap.is_null() && fmt_cap.as_bool() != Some(false);
            }
            if let Some(rfmt_cap) = caps.get("documentRangeFormattingProvider") {
                client.supports_range_formatting =
                    !rfmt_cap.is_null() && rfmt_cap.as_bool() != Some(false);
            }
            if let Some(fold_cap) = caps.get("foldingRangeProvider") {
                client.supports_folding_range =
                    !fold_cap.is_null() && fold_cap.as_bool() != Some(false);
            }
            if let Some(diag_cap) = caps.get("diagnosticProvider")
                && !diag_cap.is_null()
                && diag_cap.as_bool() != Some(false)
            {
                client.supports_pull_diagnostics = true;
                client.diagnostic_identifier = diag_cap
                    .get("identifier")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
            }
            if let Some(sem_cap) = caps.get("semanticTokensProvider")
                && !sem_cap.is_null()
            {
                let full_enabled = sem_cap
                    .get("full")
                    .is_none_or(|f| !f.is_null() && f.as_bool() != Some(false));
                if full_enabled
                    && let Some(legend) = sem_cap.get("legend")
                {
                    let token_types = legend
                        .get("tokenTypes")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(String::from)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let token_modifiers = legend
                        .get("tokenModifiers")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(String::from)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    if !token_types.is_empty() {
                        client.semantic_tokens_legend = Some(LspSemanticTokensLegend {
                            token_types,
                            token_modifiers,
                        });
                    }
                }
            }
        }
        for ch in extra_trigger_chars {
            if !ch.is_empty() && !client.trigger_chars.contains(&ch) {
                client.trigger_chars.push(ch);
            }
        }

        client.notify("initialized", json!({}))?;
        Ok(Arc::new(client))
    }

    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    pub fn trigger_characters(&self) -> &[String] {
        &self.trigger_chars
    }

    pub fn sync_kind(&self) -> LspTextDocumentSyncKind {
        self.sync_kind
    }

    pub fn supports_incremental_sync(&self) -> bool {
        self.sync_kind == LspTextDocumentSyncKind::Incremental
    }

    pub fn save_include_text(&self) -> bool {
        self.save_include_text
    }

    pub fn supports_formatting(&self) -> bool {
        self.supports_formatting
    }

    pub fn supports_range_formatting(&self) -> bool {
        self.supports_range_formatting
    }

    pub fn supports_folding_range(&self) -> bool {
        self.supports_folding_range
    }

    pub fn supports_pull_diagnostics(&self) -> bool {
        self.supports_pull_diagnostics
    }

    pub fn supports_semantic_tokens(&self) -> bool {
        self.semantic_tokens_legend.is_some()
    }

    pub fn did_open(&self, uri: &str, language_id: &str, version: i32, text: &str) -> Result<()> {
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": version,
                    "text": text,
                }
            }),
        )
    }

    pub fn did_change(&self, uri: &str, version: i32, text: &str) -> Result<()> {
        self.did_change_incremental(uri, version, &[LspContentChange::full(text)])
    }

    /// Sends an ordered batch of incremental or full `TextDocumentContentChangeEvent` deltas.
    pub fn did_change_incremental(
        &self,
        uri: &str,
        version: i32,
        changes: &[LspContentChange],
    ) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let encoded: Vec<Value> = changes
            .iter()
            .map(|c| {
                if let Some(range) = c.range {
                    json!({
                        "range": {
                            "start": { "line": range.start.line, "character": range.start.character },
                            "end": { "line": range.end.line, "character": range.end.character },
                        },
                        "text": c.text,
                    })
                } else {
                    json!({ "text": c.text })
                }
            })
            .collect();
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": {
                    "uri": uri,
                    "version": version,
                },
                "contentChanges": encoded,
            }),
        )
    }

    /// Notifies the language server of workspace file create/change/delete events.
    pub fn did_change_watched_files(&self, changes: &[(String, LspFileChangeType)]) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let encoded: Vec<Value> = changes
            .iter()
            .map(|(uri, kind)| {
                json!({
                    "uri": uri,
                    "type": *kind as u32,
                })
            })
            .collect();
        self.notify(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": encoded }),
        )
    }

    pub fn did_save(&self, uri: &str, text: Option<&str>) -> Result<()> {
        let mut params = json!({
            "textDocument": { "uri": uri }
        });
        if let Some(t) = text {
            params["text"] = Value::String(t.to_string());
        }
        self.notify("textDocument/didSave", params)
    }

    pub fn did_close(&self, uri: &str) -> Result<()> {
        self.notify(
            "textDocument/didClose",
            json!({
                "textDocument": { "uri": uri }
            }),
        )
    }

    pub async fn completion(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        trigger_character: Option<&str>,
    ) -> Result<Vec<LspCompletionItem>> {
        let context = if let Some(ch) = trigger_character {
            json!({ "triggerKind": 2, "triggerCharacter": ch })
        } else {
            json!({ "triggerKind": 1 })
        };
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
            "context": context,
        });
        let val = self
            .request_with_timeout("textDocument/completion", params, Duration::from_secs(6))
            .await?;

        let raw_items = if let Some(arr) = val.as_array() {
            arr.as_slice()
        } else if let Some(arr) = val.get("items").and_then(Value::as_array) {
            arr.as_slice()
        } else {
            return Ok(Vec::new());
        };

        let mut items: Vec<LspCompletionItem> = raw_items
            .iter()
            .filter_map(parse_completion_item)
            .collect();
        items.sort_by(|a, b| a.sort_text.cmp(&b.sort_text));
        items.truncate(80);
        Ok(items)
    }

    pub async fn hover(&self, uri: &str, line: u32, character: u32) -> Result<Option<LspHover>> {
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        let val = self
            .request_with_timeout("textDocument/hover", params, Duration::from_secs(5))
            .await?;
        if val.is_null() {
            return Ok(None);
        }
        let Some(contents) = val.get("contents").and_then(extract_markup_text) else {
            return Ok(None);
        };
        let trimmed = contents.trim().to_string();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let range = val.get("range").and_then(parse_range);
        Ok(Some(LspHover {
            contents: trimmed,
            range,
        }))
    }

    pub async fn goto_definition(
        &self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Result<Vec<LspLocation>> {
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        let val = self
            .request_with_timeout("textDocument/definition", params, Duration::from_secs(6))
            .await?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        Ok(parse_locations(&val))
    }

    pub async fn format_document(
        &self,
        uri: &str,
        tab_size: u8,
        insert_spaces: bool,
    ) -> Result<Vec<LspTextEdit>> {
        let params = json!({
            "textDocument": { "uri": uri },
            "options": {
                "tabSize": tab_size,
                "insertSpaces": insert_spaces,
            }
        });
        let val = self
            .request_with_timeout("textDocument/formatting", params, Duration::from_secs(8))
            .await?;
        Ok(parse_sorted_text_edits(&val))
    }

    /// Formats a specific selection range (`textDocument/rangeFormatting`).
    pub async fn format_range(
        &self,
        uri: &str,
        range: LspRange,
        tab_size: u8,
        insert_spaces: bool,
    ) -> Result<Vec<LspTextEdit>> {
        if !self.supports_range_formatting {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": range.start.line, "character": range.start.character },
                "end": { "line": range.end.line, "character": range.end.character },
            },
            "options": {
                "tabSize": tab_size,
                "insertSpaces": insert_spaces,
            }
        });
        let val = self
            .request_with_timeout(
                "textDocument/rangeFormatting",
                params,
                Duration::from_secs(8),
            )
            .await?;
        Ok(parse_sorted_text_edits(&val))
    }

    /// Pulls document diagnostics using LSP 3.17 `textDocument/diagnostic` with optional
    /// `previousResultId` so unchanged files transfer minimal payload over remote links.
    pub async fn document_diagnostic(
        &self,
        uri: &str,
        previous_result_id: Option<&str>,
    ) -> Result<Option<LspDocumentDiagnosticReport>> {
        if !self.supports_pull_diagnostics {
            return Ok(None);
        }
        let mut params = json!({
            "textDocument": { "uri": uri },
        });
        if let Some(id) = &self.diagnostic_identifier {
            params["identifier"] = Value::String(id.clone());
        }
        if let Some(prev) = previous_result_id {
            params["previousResultId"] = Value::String(prev.to_string());
        }
        let val = self
            .request_with_timeout("textDocument/diagnostic", params, Duration::from_secs(8))
            .await?;
        Ok(parse_document_diagnostic_report(&val))
    }

    /// Requests semantic code folding ranges from the language plugin (`textDocument/foldingRange`).
    pub async fn folding_ranges(&self, uri: &str) -> Result<Vec<LspFoldingRange>> {
        if !self.supports_folding_range {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
        });
        let val = self
            .request_with_timeout("textDocument/foldingRange", params, Duration::from_secs(6))
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        let mut ranges: Vec<LspFoldingRange> = arr.iter().filter_map(parse_folding_range).collect();
        ranges.sort_by_key(|r| (r.start_line, r.end_line));
        Ok(ranges)
    }

    /// Requests full semantic highlight tokens from the language plugin (`textDocument/semanticTokens/full`).
    pub async fn semantic_tokens_full(&self, uri: &str) -> Result<Vec<LspSemanticToken>> {
        let Some(legend) = &self.semantic_tokens_legend else {
            return Ok(Vec::new());
        };
        let params = json!({
            "textDocument": { "uri": uri },
        });
        let val = self
            .request_with_timeout(
                "textDocument/semanticTokens/full",
                params,
                Duration::from_secs(6),
            )
            .await?;
        let Some(raw) = val.get("data").and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        let nums: Vec<u64> = raw.iter().filter_map(Value::as_u64).collect();
        Ok(decode_semantic_tokens(&nums, legend))
    }

    pub async fn shutdown(&self) {
        let _ = self
            .request_with_timeout("shutdown", Value::Null, Duration::from_secs(2))
            .await;
        let _ = self.notify("exit", Value::Null);
        if let Some(close) = self._closer.lock().await.take() {
            close();
        }
    }

    fn notify(&self, method: &str, params: Value) -> Result<()> {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let frame = encode_lsp_message(&msg)?;
        self.stdin_tx
            .send(frame)
            .map_err(|_| anyhow!("LSP server stdin closed"))
    }

    async fn request_with_timeout(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);

        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let frame = encode_lsp_message(&msg)?;
        if self.stdin_tx.send(frame).is_err() {
            self.pending.lock().await.remove(&id);
            bail!("LSP server stdin closed while sending `{method}`");
        }

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(anyhow!("LSP channel dropped awaiting `{method}`")),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(anyhow!("LSP request `{method}` timed out"))
            }
        }
    }
}

fn parse_sorted_text_edits(val: &Value) -> Vec<LspTextEdit> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let mut edits: Vec<LspTextEdit> = arr.iter().filter_map(parse_text_edit).collect();
    // Sort bottom-to-top so applying edits sequentially never shifts earlier coordinates.
    edits.sort_by(|a, b| {
        b.range
            .start
            .cmp(&a.range.start)
            .then_with(|| b.range.end.cmp(&a.range.end))
    });
    edits
}

async fn handle_incoming_message(
    msg: Value,
    pending: &PendingMap,
    reply_tx: &mpsc::UnboundedSender<Vec<u8>>,
    event_tx: &mpsc::UnboundedSender<LspEvent>,
) {
    let has_method = msg.get("method").and_then(Value::as_str);
    let has_id = msg.get("id").filter(|v| !v.is_null());

    match (has_method, has_id) {
        // Response to one of our requests
        (None, Some(id_val)) => {
            if let Some(id) = id_val.as_i64()
                && let Some(tx) = pending.lock().await.remove(&id)
            {
                if let Some(err) = msg.get("error") {
                    let msg_str = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("LSP error")
                        .to_string();
                    let _ = tx.send(Err(anyhow!(msg_str)));
                } else {
                    let result = msg.get("result").cloned().unwrap_or(Value::Null);
                    let _ = tx.send(Ok(result));
                }
            }
        }
        // Server-to-client request: reply politely so rust-analyzer / pyright never stall
        (Some(method), Some(id_val)) => {
            let result = match method {
                "workspace/configuration" => {
                    let count = msg
                        .get("params")
                        .and_then(|p| p.get("items"))
                        .and_then(Value::as_array)
                        .map(|a| a.len())
                        .unwrap_or(1);
                    Value::Array(vec![Value::Object(Default::default()); count])
                }
                _ => Value::Null,
            };
            let resp = json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "result": result,
            });
            if let Ok(frame) = encode_lsp_message(&resp) {
                let _ = reply_tx.send(frame);
            }
        }
        // Server-to-client notification
        (Some(method), None) => match method {
            "textDocument/publishDiagnostics" => {
                if let Some(params) = msg.get("params")
                    && let Some(uri) = params.get("uri").and_then(Value::as_str)
                {
                    let diags = params
                        .get("diagnostics")
                        .and_then(Value::as_array)
                        .map(|arr| arr.iter().filter_map(parse_diagnostic).collect())
                        .unwrap_or_default();
                    let _ = event_tx.send(LspEvent::Diagnostics {
                        uri: uri.to_string(),
                        diagnostics: diags,
                    });
                }
            }
            "$/progress" => {
                if let Some(params) = msg.get("params")
                    && let Some(progress) = parse_progress(params)
                {
                    let _ = event_tx.send(LspEvent::Progress(progress));
                }
            }
            "window/logMessage" | "window/showMessage" => {
                if let Some(text) = msg
                    .get("params")
                    .and_then(|p| p.get("message"))
                    .and_then(Value::as_str)
                {
                    let _ = event_tx.send(LspEvent::LogMessage(text.to_string()));
                }
            }
            _ => {}
        },
        (None, None) => {}
    }
}
