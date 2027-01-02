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
    LspCallHierarchyCall, LspCallHierarchyItem, LspCodeAction, LspCodeLens, LspColorInfo,
    LspCompletionItem, LspContentChange, LspDiagnostic, LspDocumentDiagnosticReport,
    LspDocumentHighlight, LspDocumentLink, LspDocumentSymbol, LspEvent, LspFileChangeType,
    LspFoldingRange, LspHover, LspInlayHint, LspLocation, LspPrepareRename, LspRange,
    LspRefreshKind, LspSemanticToken, LspSemanticTokensDeltaResponse, LspSemanticTokensLegend,
    LspSignatureHelp, LspTextDocumentSyncKind, LspTextEdit, LspWorkspaceEdit, LspWorkspaceFolder,
    LspWorkspaceSymbol, decode_semantic_tokens_u32, extract_markup_text, parse_call_hierarchy_item, parse_code_action,
    parse_code_lens, parse_color_info, parse_completion_item, parse_diagnostic,
    parse_document_diagnostic_report, parse_document_highlight, parse_document_link,
    parse_document_symbols, parse_folding_range, parse_incoming_call, parse_inlay_hint,
    parse_locations, parse_outgoing_call, parse_prepare_rename, parse_progress, parse_range,
    parse_selection_range_chain, parse_semantic_tokens_delta, parse_signature_help,
    parse_text_edit, parse_workspace_edit, parse_workspace_symbols, sort_text_edits_descending,
};

type PendingMap = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value>>>>>;

/// Universal asynchronous Language Server Protocol (LSP 3.17) JSON-RPC 2.0 client.
pub struct LspClient {
    server_name: String,
    stdin_tx: mpsc::UnboundedSender<Vec<u8>>,
    pending: PendingMap,
    next_id: AtomicI64,
    trigger_chars: Vec<String>,
    signature_trigger_chars: Vec<String>,
    signature_retrigger_chars: Vec<String>,
    sync_kind: LspTextDocumentSyncKind,
    save_include_text: bool,
    supports_completion_resolve: bool,
    supports_formatting: bool,
    supports_range_formatting: bool,
    supports_folding_range: bool,
    supports_pull_diagnostics: bool,
    supports_inlay_hint: bool,
    supports_document_highlight: bool,
    supports_signature_help: bool,
    supports_references: bool,
    supports_implementation: bool,
    supports_type_definition: bool,
    supports_document_symbol: bool,
    supports_workspace_symbol: bool,
    supports_document_link: bool,
    supports_document_link_resolve: bool,
    supports_code_lens: bool,
    supports_code_lens_resolve: bool,
    supports_execute_command: bool,
    supports_code_action: bool,
    supports_code_action_resolve: bool,
    supports_rename: bool,
    supports_prepare_rename: bool,
    supports_document_color: bool,
    supports_selection_range: bool,
    supports_call_hierarchy: bool,
    supports_workspace_folders_change: bool,
    on_type_formatting_triggers: Vec<String>,
    diagnostic_identifier: Option<String>,
    semantic_tokens_legend: Option<LspSemanticTokensLegend>,
    supports_semantic_tokens_full: bool,
    supports_semantic_tokens_delta: bool,
    supports_semantic_tokens_range: bool,
    _closer: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl LspClient {
    /// Starts an LSP client on top of `transport` and completes the `initialize` -> `initialized` handshake.
    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        mut transport: LspTransport,
        root_uri: &str,
        workspace_folders: Vec<LspWorkspaceFolder>,
        server_name: String,
        initialization_options: Option<Value>,
        workspace_settings: Option<Value>,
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
        let settings_reader = Arc::new(workspace_settings.unwrap_or_else(|| json!({})));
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
                                        &settings_reader,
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
            signature_trigger_chars: vec!["(".to_string(), ",".to_string()],
            signature_retrigger_chars: vec![",".to_string()],
            sync_kind: LspTextDocumentSyncKind::Full,
            save_include_text: false,
            supports_completion_resolve: false,
            supports_formatting: true,
            supports_range_formatting: false,
            supports_folding_range: false,
            supports_pull_diagnostics: false,
            supports_inlay_hint: false,
            supports_document_highlight: false,
            supports_signature_help: false,
            supports_references: false,
            supports_implementation: false,
            supports_type_definition: false,
            supports_document_symbol: false,
            supports_workspace_symbol: false,
            supports_document_link: false,
            supports_document_link_resolve: false,
            supports_code_lens: false,
            supports_code_lens_resolve: false,
            supports_execute_command: false,
            supports_code_action: false,
            supports_code_action_resolve: false,
            supports_rename: false,
            supports_prepare_rename: false,
            supports_document_color: false,
            supports_selection_range: false,
            supports_call_hierarchy: false,
            supports_workspace_folders_change: false,
            on_type_formatting_triggers: Vec::new(),
            diagnostic_identifier: None,
            semantic_tokens_legend: None,
            supports_semantic_tokens_full: false,
            supports_semantic_tokens_delta: false,
            supports_semantic_tokens_range: false,
            _closer: Mutex::new(Some(closer)),
        };

        let code_action_caps = json!({
            "dynamicRegistration": false,
            "isPreferredSupport": true,
            "dataSupport": true,
            "resolveSupport": {
                "properties": ["edit"]
            },
            "codeActionLiteralSupport": {
                "codeActionKind": {
                    "valueSet": [
                        "",
                        "quickfix",
                        "refactor",
                        "refactor.extract",
                        "refactor.inline",
                        "refactor.rewrite",
                        "source",
                        "source.organizeImports"
                    ]
                }
            }
        });
        let semantic_tokens_caps = json!({
            "dynamicRegistration": false,
            "requests": {
                "range": true,
                "full": { "delta": true }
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
        });
        let text_document_caps = json!({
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
                    "insertReplaceSupport": true,
                    "resolveSupport": {
                        "properties": ["documentation", "detail", "additionalTextEdits"]
                    }
                }
            },
            "hover": {
                "dynamicRegistration": false,
                "contentFormat": ["plaintext", "markdown"]
            },
            "signatureHelp": {
                "dynamicRegistration": false,
                "contextSupport": true,
                "signatureInformation": {
                    "documentationFormat": ["plaintext", "markdown"],
                    "parameterInformation": { "labelOffsetSupport": true },
                    "activeParameterSupport": true
                }
            },
            "definition": { "dynamicRegistration": false, "linkSupport": true },
            "implementation": { "dynamicRegistration": false, "linkSupport": true },
            "typeDefinition": { "dynamicRegistration": false, "linkSupport": true },
            "references": { "dynamicRegistration": false },
            "documentHighlight": { "dynamicRegistration": false },
            "documentSymbol": {
                "dynamicRegistration": false,
                "hierarchicalDocumentSymbolSupport": true
            },
            "inlayHint": { "dynamicRegistration": false },
            "documentLink": { "dynamicRegistration": false, "tooltipSupport": true },
            "codeLens": { "dynamicRegistration": false },
            "codeAction": code_action_caps,
            "rename": { "dynamicRegistration": false, "prepareSupport": true },
            "formatting": { "dynamicRegistration": false },
            "rangeFormatting": { "dynamicRegistration": false },
            "onTypeFormatting": { "dynamicRegistration": false },
            "colorProvider": { "dynamicRegistration": false },
            "selectionRange": { "dynamicRegistration": false },
            "callHierarchy": { "dynamicRegistration": false },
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
            "semanticTokens": semantic_tokens_caps,
            "publishDiagnostics": { "relatedInformation": true }
        });
        let workspace_caps = json!({
            "workspaceFolders": true,
            "configuration": true,
            "semanticTokens": { "refreshSupport": true },
            "inlayHint": { "refreshSupport": true },
            "codeLens": { "refreshSupport": true },
            "diagnostics": { "refreshSupport": true },
            "symbol": { "dynamicRegistration": false },
            "executeCommand": { "dynamicRegistration": false },
            "didChangeWatchedFiles": {
                "dynamicRegistration": true,
                "relativePatternSupport": true
            }
        });
        let init_folders: Vec<Value> = if workspace_folders.is_empty() {
            vec![json!({
                "uri": root_uri,
                "name": root_uri.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("workspace"),
            })]
        } else {
            workspace_folders
                .into_iter()
                .map(|f| json!({ "uri": f.uri, "name": f.name }))
                .collect()
        };
        let mut init_params = json!({
            "processId": std::process::id(),
            "clientInfo": {
                "name": "yare",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "rootUri": root_uri,
            "workspaceFolders": init_folders,
            "capabilities": {
                "general": {
                    "positionEncodings": ["utf-16"]
                },
                "textDocument": text_document_caps,
                "window": {
                    "workDoneProgress": true
                },
                "workspace": workspace_caps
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
            if let Some(comp_cap) = caps.get("completionProvider") {
                if let Some(chars) = comp_cap
                    .get("triggerCharacters")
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
                client.supports_completion_resolve = comp_cap
                    .get("resolveProvider")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            }
            if let Some(sig_cap) = caps.get("signatureHelpProvider")
                && !sig_cap.is_null()
                && sig_cap.as_bool() != Some(false)
            {
                client.supports_signature_help = true;
                if let Some(chars) = sig_cap.get("triggerCharacters").and_then(Value::as_array) {
                    let parsed: Vec<String> = chars
                        .iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect();
                    if !parsed.is_empty() {
                        client.signature_trigger_chars = parsed;
                    }
                }
                if let Some(chars) = sig_cap
                    .get("retriggerCharacters")
                    .and_then(Value::as_array)
                {
                    let parsed: Vec<String> = chars
                        .iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect();
                    if !parsed.is_empty() {
                        client.signature_retrigger_chars = parsed;
                    }
                }
            }
            let cap_enabled = |key: &str| {
                caps.get(key)
                    .is_some_and(|v| !v.is_null() && v.as_bool() != Some(false))
            };
            client.supports_inlay_hint = cap_enabled("inlayHintProvider");
            client.supports_document_highlight = cap_enabled("documentHighlightProvider");
            client.supports_references = cap_enabled("referencesProvider");
            client.supports_implementation = cap_enabled("implementationProvider");
            client.supports_type_definition = cap_enabled("typeDefinitionProvider");
            client.supports_document_symbol = cap_enabled("documentSymbolProvider");
            client.supports_workspace_symbol = cap_enabled("workspaceSymbolProvider");
            if let Some(dl_cap) = caps.get("documentLinkProvider")
                && !dl_cap.is_null()
                && dl_cap.as_bool() != Some(false)
            {
                client.supports_document_link = true;
                client.supports_document_link_resolve = dl_cap
                    .get("resolveProvider")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            }
            if let Some(cl_cap) = caps.get("codeLensProvider")
                && !cl_cap.is_null()
                && cl_cap.as_bool() != Some(false)
            {
                client.supports_code_lens = true;
                client.supports_code_lens_resolve = cl_cap
                    .get("resolveProvider")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            }
            client.supports_execute_command = cap_enabled("executeCommandProvider");
            if let Some(ca_cap) = caps.get("codeActionProvider")
                && !ca_cap.is_null()
                && ca_cap.as_bool() != Some(false)
            {
                client.supports_code_action = true;
                client.supports_code_action_resolve = ca_cap
                    .get("resolveProvider")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            }
            if let Some(rn_cap) = caps.get("renameProvider")
                && !rn_cap.is_null()
                && rn_cap.as_bool() != Some(false)
            {
                client.supports_rename = true;
                client.supports_prepare_rename = rn_cap
                    .get("prepareProvider")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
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
            client.supports_document_color = cap_enabled("colorProvider");
            client.supports_selection_range = cap_enabled("selectionRangeProvider");
            client.supports_call_hierarchy = cap_enabled("callHierarchyProvider");
            if let Some(wf_cap) = caps.get("workspace").and_then(|w| w.get("workspaceFolders"))
                && wf_cap.get("supported").and_then(Value::as_bool) != Some(false)
                && let Some(change_notif) = wf_cap.get("changeNotifications")
            {
                client.supports_workspace_folders_change = change_notif.as_bool() == Some(true)
                    || change_notif.as_str().is_some_and(|s| !s.is_empty());
            }
            if let Some(otf) = caps.get("documentOnTypeFormattingProvider")
                && !otf.is_null()
            {
                let mut triggers = Vec::new();
                if let Some(first) = otf.get("firstTriggerCharacter").and_then(Value::as_str)
                    && !first.is_empty()
                {
                    triggers.push(first.to_string());
                }
                if let Some(more) = otf.get("moreTriggerCharacter").and_then(Value::as_array) {
                    for ch in more.iter().filter_map(Value::as_str) {
                        if !ch.is_empty() && !triggers.iter().any(|t| t == ch) {
                            triggers.push(ch.to_string());
                        }
                    }
                }
                client.on_type_formatting_triggers = triggers;
            }
            if let Some(sem_cap) = caps.get("semanticTokensProvider")
                && !sem_cap.is_null()
            {
                let full_cap = sem_cap.get("full");
                let full_enabled =
                    full_cap.is_none_or(|f| !f.is_null() && f.as_bool() != Some(false));
                let delta_enabled = full_cap
                    .and_then(|f| f.get("delta"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let range_enabled = sem_cap
                    .get("range")
                    .is_some_and(|r| !r.is_null() && r.as_bool() != Some(false));
                if (full_enabled || range_enabled)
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
                        client.supports_semantic_tokens_full = full_enabled;
                        client.supports_semantic_tokens_delta = full_enabled && delta_enabled;
                        client.supports_semantic_tokens_range = range_enabled;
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

    pub fn signature_trigger_characters(&self) -> &[String] {
        &self.signature_trigger_chars
    }

    pub fn signature_retrigger_characters(&self) -> &[String] {
        &self.signature_retrigger_chars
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

    pub fn supports_completion_resolve(&self) -> bool {
        self.supports_completion_resolve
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

    pub fn supports_inlay_hint(&self) -> bool {
        self.supports_inlay_hint
    }

    pub fn supports_document_highlight(&self) -> bool {
        self.supports_document_highlight
    }

    pub fn supports_signature_help(&self) -> bool {
        self.supports_signature_help
    }

    pub fn supports_references(&self) -> bool {
        self.supports_references
    }

    pub fn supports_implementation(&self) -> bool {
        self.supports_implementation
    }

    pub fn supports_type_definition(&self) -> bool {
        self.supports_type_definition
    }

    pub fn supports_document_symbol(&self) -> bool {
        self.supports_document_symbol
    }

    pub fn supports_workspace_symbol(&self) -> bool {
        self.supports_workspace_symbol
    }

    pub fn supports_document_link(&self) -> bool {
        self.supports_document_link
    }

    pub fn supports_document_link_resolve(&self) -> bool {
        self.supports_document_link_resolve
    }

    pub fn supports_code_lens(&self) -> bool {
        self.supports_code_lens
    }

    pub fn supports_code_lens_resolve(&self) -> bool {
        self.supports_code_lens_resolve
    }

    pub fn supports_execute_command(&self) -> bool {
        self.supports_execute_command
    }

    pub fn supports_code_action(&self) -> bool {
        self.supports_code_action
    }

    pub fn supports_code_action_resolve(&self) -> bool {
        self.supports_code_action_resolve
    }

    pub fn supports_rename(&self) -> bool {
        self.supports_rename
    }

    pub fn supports_prepare_rename(&self) -> bool {
        self.supports_prepare_rename
    }

    pub fn supports_semantic_tokens(&self) -> bool {
        self.semantic_tokens_legend.is_some() && self.supports_semantic_tokens_full
    }

    pub fn supports_semantic_tokens_delta(&self) -> bool {
        self.semantic_tokens_legend.is_some() && self.supports_semantic_tokens_delta
    }

    pub fn supports_semantic_tokens_range(&self) -> bool {
        self.semantic_tokens_legend.is_some() && self.supports_semantic_tokens_range
    }

    pub fn supports_document_color(&self) -> bool {
        self.supports_document_color
    }

    pub fn supports_selection_range(&self) -> bool {
        self.supports_selection_range
    }

    pub fn supports_call_hierarchy(&self) -> bool {
        self.supports_call_hierarchy
    }

    pub fn supports_workspace_folders_change(&self) -> bool {
        self.supports_workspace_folders_change
    }

    pub fn on_type_formatting_triggers(&self) -> &[String] {
        &self.on_type_formatting_triggers
    }

    pub fn decode_semantic_tokens_raw(&self, data: &[u32]) -> Vec<LspSemanticToken> {
        let Some(legend) = &self.semantic_tokens_legend else {
            return Vec::new();
        };
        decode_semantic_tokens_u32(data, legend)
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

    /// Notifies the language server when workspace folders are dynamically added or removed
    /// (`workspace/didChangeWorkspaceFolders`).
    pub fn did_change_workspace_folders(
        &self,
        added: &[LspWorkspaceFolder],
        removed: &[LspWorkspaceFolder],
    ) -> Result<()> {
        if added.is_empty() && removed.is_empty() {
            return Ok(());
        }
        let encode = |list: &[LspWorkspaceFolder]| -> Vec<Value> {
            list.iter()
                .map(|f| json!({ "uri": f.uri, "name": f.name }))
                .collect()
        };
        self.notify(
            "workspace/didChangeWorkspaceFolders",
            json!({
                "event": {
                    "added": encode(added),
                    "removed": encode(removed),
                }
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

        let retain_raw = self.supports_completion_resolve;
        let mut items: Vec<LspCompletionItem> = raw_items
            .iter()
            .filter_map(|raw| {
                let mut item = parse_completion_item(raw)?;
                if retain_raw && item.additional_text_edits.is_empty() {
                    item.raw_item = Some(raw.clone());
                }
                Some(item)
            })
            .collect();
        items.sort_by(|a, b| a.sort_text.cmp(&b.sort_text));
        items.truncate(80);
        Ok(items)
    }

    /// Resolves lazy fields (e.g. `additionalTextEdits` for auto-imports) on a completion item.
    pub async fn resolve_completion_item(&self, raw_item: &Value) -> Result<LspCompletionItem> {
        let val = self
            .request_with_timeout(
                "completionItem/resolve",
                raw_item.clone(),
                Duration::from_secs(5),
            )
            .await?;
        parse_completion_item(&val)
            .ok_or_else(|| anyhow!("failed to parse resolved completion item"))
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
        let (_, data) = self.semantic_tokens_full_raw(uri).await?;
        Ok(self.decode_semantic_tokens_raw(&data))
    }

    /// Requests full semantic tokens returning `(result_id, raw_relative_u32_data)` so subsequent edits
    /// can issue lightweight `textDocument/semanticTokens/full/delta` patches.
    pub async fn semantic_tokens_full_raw(&self, uri: &str) -> Result<(Option<String>, Vec<u32>)> {
        if !self.supports_semantic_tokens() {
            return Ok((None, Vec::new()));
        }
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
        let result_id = val.get("resultId").and_then(Value::as_str).map(String::from);
        let Some(raw) = val.get("data").and_then(Value::as_array) else {
            return Ok((result_id, Vec::new()));
        };
        let nums: Vec<u32> = raw
            .iter()
            .filter_map(Value::as_u64)
            .map(|n| n as u32)
            .collect();
        Ok((result_id, nums))
    }

    /// Requests incremental semantic token edits relative to `previous_result_id`
    /// (`textDocument/semanticTokens/full/delta`), minimizing payload over SSH/Relay on edits.
    pub async fn semantic_tokens_full_delta(
        &self,
        uri: &str,
        previous_result_id: &str,
    ) -> Result<Option<LspSemanticTokensDeltaResponse>> {
        if !self.supports_semantic_tokens_delta() {
            return Ok(None);
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "previousResultId": previous_result_id,
        });
        let val = self
            .request_with_timeout(
                "textDocument/semanticTokens/full/delta",
                params,
                Duration::from_secs(6),
            )
            .await?;
        Ok(parse_semantic_tokens_delta(&val))
    }

    /// Requests semantic tokens only for a viewport range (`textDocument/semanticTokens/range`)
    /// so very large files highlight visible lines immediately without scanning the whole document.
    pub async fn semantic_tokens_range(
        &self,
        uri: &str,
        range: LspRange,
    ) -> Result<Vec<LspSemanticToken>> {
        let Some(legend) = &self.semantic_tokens_legend else {
            return Ok(Vec::new());
        };
        if !self.supports_semantic_tokens_range {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": range.start.line, "character": range.start.character },
                "end": { "line": range.end.line, "character": range.end.character },
            }
        });
        let val = self
            .request_with_timeout(
                "textDocument/semanticTokens/range",
                params,
                Duration::from_secs(5),
            )
            .await?;
        let Some(raw) = val.get("data").and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        let nums: Vec<u32> = raw
            .iter()
            .filter_map(Value::as_u64)
            .map(|n| n as u32)
            .collect();
        Ok(decode_semantic_tokens_u32(&nums, legend))
    }

    /// Requests inline color literal locations (`textDocument/documentColor`).
    pub async fn document_colors(&self, uri: &str) -> Result<Vec<LspColorInfo>> {
        if !self.supports_document_color {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
        });
        let val = self
            .request_with_timeout("textDocument/documentColor", params, Duration::from_secs(5))
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        Ok(arr.iter().filter_map(parse_color_info).collect())
    }

    /// Requests nested semantic selection ranges at `(line, character)` (`textDocument/selectionRange`),
    /// returned from innermost to outermost.
    pub async fn selection_ranges(
        &self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Result<Vec<LspRange>> {
        if !self.supports_selection_range {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "positions": [{ "line": line, "character": character }],
        });
        let val = self
            .request_with_timeout("textDocument/selectionRange", params, Duration::from_secs(4))
            .await?;
        let Some(first) = val.as_array().and_then(|a| a.first()) else {
            return Ok(Vec::new());
        };
        Ok(parse_selection_range_chain(first))
    }

    /// Prepares call hierarchy items at `(line, character)` (`textDocument/prepareCallHierarchy`).
    pub async fn prepare_call_hierarchy(
        &self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Result<Vec<LspCallHierarchyItem>> {
        if !self.supports_call_hierarchy {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        let val = self
            .request_with_timeout(
                "textDocument/prepareCallHierarchy",
                params,
                Duration::from_secs(6),
            )
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        Ok(arr.iter().filter_map(parse_call_hierarchy_item).collect())
    }

    /// Queries incoming callers for a call hierarchy item (`callHierarchy/incomingCalls`).
    pub async fn incoming_calls(
        &self,
        item: &LspCallHierarchyItem,
    ) -> Result<Vec<LspCallHierarchyCall>> {
        if !self.supports_call_hierarchy {
            return Ok(Vec::new());
        }
        let params = json!({ "item": item.raw_item });
        let val = self
            .request_with_timeout("callHierarchy/incomingCalls", params, Duration::from_secs(6))
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        Ok(arr.iter().filter_map(parse_incoming_call).collect())
    }

    /// Queries outgoing callees for a call hierarchy item (`callHierarchy/outgoingCalls`).
    pub async fn outgoing_calls(
        &self,
        item: &LspCallHierarchyItem,
    ) -> Result<Vec<LspCallHierarchyCall>> {
        if !self.supports_call_hierarchy {
            return Ok(Vec::new());
        }
        let params = json!({ "item": item.raw_item });
        let val = self
            .request_with_timeout("callHierarchy/outgoingCalls", params, Duration::from_secs(6))
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        Ok(arr.iter().filter_map(parse_outgoing_call).collect())
    }

    /// Requests on-type formatting edits after typing `ch` (`textDocument/onTypeFormatting`).
    pub async fn format_on_type(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        ch: &str,
        tab_size: u8,
        insert_spaces: bool,
    ) -> Result<Vec<LspTextEdit>> {
        if self.on_type_formatting_triggers.is_empty() {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
            "ch": ch,
            "options": {
                "tabSize": tab_size,
                "insertSpaces": insert_spaces,
            }
        });
        let val = self
            .request_with_timeout(
                "textDocument/onTypeFormatting",
                params,
                Duration::from_secs(3),
            )
            .await?;
        Ok(parse_sorted_text_edits(&val))
    }

    /// Requests inline type/parameter hints (`textDocument/inlayHint`) for `range`.
    pub async fn inlay_hints(&self, uri: &str, range: LspRange) -> Result<Vec<LspInlayHint>> {
        if !self.supports_inlay_hint {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": range.start.line, "character": range.start.character },
                "end": { "line": range.end.line, "character": range.end.character },
            }
        });
        let val = self
            .request_with_timeout("textDocument/inlayHint", params, Duration::from_secs(6))
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        Ok(arr.iter().filter_map(parse_inlay_hint).collect())
    }

    /// Requests same-symbol occurrences in the active document (`textDocument/documentHighlight`).
    pub async fn document_highlights(
        &self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Result<Vec<LspDocumentHighlight>> {
        if !self.supports_document_highlight {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        let val = self
            .request_with_timeout(
                "textDocument/documentHighlight",
                params,
                Duration::from_secs(4),
            )
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        Ok(arr.iter().filter_map(parse_document_highlight).collect())
    }

    /// Requests active call signature & parameter info (`textDocument/signatureHelp`).
    pub async fn signature_help(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        trigger_character: Option<&str>,
        is_retrigger: bool,
    ) -> Result<Option<LspSignatureHelp>> {
        if !self.supports_signature_help {
            return Ok(None);
        }
        let mut context = json!({
            "triggerKind": if trigger_character.is_some() { 2 } else { 1 },
            "isRetrigger": is_retrigger,
        });
        if let Some(ch) = trigger_character {
            context["triggerCharacter"] = Value::String(ch.to_string());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
            "context": context,
        });
        let val = self
            .request_with_timeout("textDocument/signatureHelp", params, Duration::from_secs(4))
            .await?;
        if val.is_null() {
            return Ok(None);
        }
        Ok(parse_signature_help(&val))
    }

    /// Finds all symbol references across the workspace (`textDocument/references`).
    pub async fn references(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        include_declaration: bool,
    ) -> Result<Vec<LspLocation>> {
        if !self.supports_references {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
            "context": { "includeDeclaration": include_declaration },
        });
        let val = self
            .request_with_timeout("textDocument/references", params, Duration::from_secs(8))
            .await?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        Ok(parse_locations(&val))
    }

    /// Navigates to trait/interface implementations (`textDocument/implementation`).
    pub async fn goto_implementation(
        &self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Result<Vec<LspLocation>> {
        if !self.supports_implementation {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        let val = self
            .request_with_timeout(
                "textDocument/implementation",
                params,
                Duration::from_secs(6),
            )
            .await?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        Ok(parse_locations(&val))
    }

    /// Navigates to a symbol's type definition (`textDocument/typeDefinition`).
    pub async fn goto_type_definition(
        &self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Result<Vec<LspLocation>> {
        if !self.supports_type_definition {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        let val = self
            .request_with_timeout(
                "textDocument/typeDefinition",
                params,
                Duration::from_secs(6),
            )
            .await?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        Ok(parse_locations(&val))
    }

    /// Requests document outline symbols (`textDocument/documentSymbol`).
    pub async fn document_symbols(&self, uri: &str) -> Result<Vec<LspDocumentSymbol>> {
        if !self.supports_document_symbol {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
        });
        let val = self
            .request_with_timeout(
                "textDocument/documentSymbol",
                params,
                Duration::from_secs(6),
            )
            .await?;
        Ok(parse_document_symbols(&val))
    }

    /// Searches symbols across the entire workspace (`workspace/symbol`).
    pub async fn workspace_symbols(&self, query: &str) -> Result<Vec<LspWorkspaceSymbol>> {
        if !self.supports_workspace_symbol {
            return Ok(Vec::new());
        }
        let params = json!({ "query": query });
        let val = self
            .request_with_timeout("workspace/symbol", params, Duration::from_secs(6))
            .await?;
        let mut syms = parse_workspace_symbols(&val);
        syms.truncate(120);
        Ok(syms)
    }

    /// Requests clickable document links (`textDocument/documentLink`).
    pub async fn document_links(&self, uri: &str) -> Result<Vec<LspDocumentLink>> {
        if !self.supports_document_link {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
        });
        let val = self
            .request_with_timeout("textDocument/documentLink", params, Duration::from_secs(5))
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        Ok(arr.iter().filter_map(parse_document_link).collect())
    }

    /// Resolves a lazy `DocumentLink`'s target URL/URI (`documentLink/resolve`).
    pub async fn resolve_document_link(&self, raw_link: &Value) -> Result<Option<LspDocumentLink>> {
        if !self.supports_document_link_resolve {
            return Ok(None);
        }
        let val = self
            .request_with_timeout(
                "documentLink/resolve",
                raw_link.clone(),
                Duration::from_secs(5),
            )
            .await?;
        Ok(parse_document_link(&val))
    }

    /// Requests inline CodeLens annotations (`textDocument/codeLens`).
    pub async fn code_lenses(&self, uri: &str) -> Result<Vec<LspCodeLens>> {
        if !self.supports_code_lens {
            return Ok(Vec::new());
        }
        let params = json!({
            "textDocument": { "uri": uri },
        });
        let val = self
            .request_with_timeout("textDocument/codeLens", params, Duration::from_secs(5))
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        Ok(arr.iter().filter_map(parse_code_lens).collect())
    }

    /// Resolves a lazy `CodeLens`'s title and command (`codeLens/resolve`).
    pub async fn resolve_code_lens(&self, raw_lens: &Value) -> Result<Option<LspCodeLens>> {
        if !self.supports_code_lens_resolve {
            return Ok(None);
        }
        let val = self
            .request_with_timeout(
                "codeLens/resolve",
                raw_lens.clone(),
                Duration::from_secs(5),
            )
            .await?;
        Ok(parse_code_lens(&val))
    }

    /// Executes an LSP server command (`workspace/executeCommand`).
    pub async fn execute_command(&self, command: &str, arguments: &[Value]) -> Result<Value> {
        let params = json!({
            "command": command,
            "arguments": arguments,
        });
        self.request_with_timeout("workspace/executeCommand", params, Duration::from_secs(10))
            .await
    }

    /// Requests Quick Fixes and refactorings at `range` (`textDocument/codeAction`).
    pub async fn code_actions(
        &self,
        uri: &str,
        range: LspRange,
        diagnostics: &[LspDiagnostic],
    ) -> Result<Vec<LspCodeAction>> {
        if !self.supports_code_action {
            return Ok(Vec::new());
        }
        let encoded_diags: Vec<Value> = diagnostics
            .iter()
            .map(|d| {
                let mut obj = json!({
                    "range": {
                        "start": { "line": d.range.start.line, "character": d.range.start.character },
                        "end": { "line": d.range.end.line, "character": d.range.end.character },
                    },
                    "severity": d.severity as u32,
                    "message": d.message,
                });
                if let Some(code) = &d.code {
                    obj["code"] = Value::String(code.clone());
                }
                if let Some(src) = &d.source {
                    obj["source"] = Value::String(src.clone());
                }
                obj
            })
            .collect();
        let params = json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": range.start.line, "character": range.start.character },
                "end": { "line": range.end.line, "character": range.end.character },
            },
            "context": {
                "diagnostics": encoded_diags,
            }
        });
        let val = self
            .request_with_timeout("textDocument/codeAction", params, Duration::from_secs(6))
            .await?;
        let Some(arr) = val.as_array() else {
            return Ok(Vec::new());
        };
        let mut actions: Vec<LspCodeAction> = arr.iter().filter_map(parse_code_action).collect();
        actions.sort_by_key(|a| !a.is_preferred);
        Ok(actions)
    }

    /// Resolves a lazy `CodeAction`'s workspace edit (`codeAction/resolve`).
    pub async fn resolve_code_action(&self, raw_action: &Value) -> Result<Option<LspCodeAction>> {
        if !self.supports_code_action_resolve {
            return Ok(None);
        }
        let val = self
            .request_with_timeout(
                "codeAction/resolve",
                raw_action.clone(),
                Duration::from_secs(6),
            )
            .await?;
        Ok(parse_code_action(&val))
    }

    /// Checks whether the symbol at `(line, character)` can be renamed (`textDocument/prepareRename`).
    pub async fn prepare_rename(
        &self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Result<Option<LspPrepareRename>> {
        if !self.supports_prepare_rename {
            return Ok(None);
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        let val = self
            .request_with_timeout("textDocument/prepareRename", params, Duration::from_secs(5))
            .await?;
        Ok(parse_prepare_rename(&val))
    }

    /// Renames a symbol across the workspace (`textDocument/rename`).
    pub async fn rename(
        &self,
        uri: &str,
        line: u32,
        character: u32,
        new_name: &str,
    ) -> Result<Option<LspWorkspaceEdit>> {
        if !self.supports_rename {
            return Ok(None);
        }
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
            "newName": new_name,
        });
        let val = self
            .request_with_timeout("textDocument/rename", params, Duration::from_secs(8))
            .await?;
        if val.is_null() {
            return Ok(None);
        }
        Ok(parse_workspace_edit(&val))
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
                let _ = self.notify("$/cancelRequest", json!({ "id": id }));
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
    sort_text_edits_descending(&mut edits);
    edits
}

async fn handle_incoming_message(
    msg: Value,
    pending: &PendingMap,
    reply_tx: &mpsc::UnboundedSender<Vec<u8>>,
    event_tx: &mpsc::UnboundedSender<LspEvent>,
    workspace_settings: &Value,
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
                    let items = msg
                        .get("params")
                        .and_then(|p| p.get("items"))
                        .and_then(Value::as_array);
                    let values: Vec<Value> = match items {
                        Some(arr) => arr
                            .iter()
                            .map(|item| {
                                let section = item.get("section").and_then(Value::as_str);
                                resolve_configuration_section(workspace_settings, section)
                            })
                            .collect(),
                        None => vec![resolve_configuration_section(workspace_settings, None)],
                    };
                    Value::Array(values)
                }
                "workspace/applyEdit" => {
                    if let Some(edit) = msg
                        .get("params")
                        .and_then(|p| p.get("edit"))
                        .and_then(parse_workspace_edit)
                    {
                        let _ = event_tx.send(LspEvent::ApplyEdit(edit));
                        json!({ "applied": true })
                    } else {
                        json!({ "applied": false })
                    }
                }
                "workspace/semanticTokens/refresh" => {
                    let _ = event_tx.send(LspEvent::Refresh(LspRefreshKind::SemanticTokens));
                    Value::Null
                }
                "workspace/inlayHint/refresh" => {
                    let _ = event_tx.send(LspEvent::Refresh(LspRefreshKind::InlayHints));
                    Value::Null
                }
                "workspace/codeLens/refresh" => {
                    let _ = event_tx.send(LspEvent::Refresh(LspRefreshKind::CodeLens));
                    Value::Null
                }
                "workspace/diagnostic/refresh" => {
                    let _ = event_tx.send(LspEvent::Refresh(LspRefreshKind::Diagnostics));
                    Value::Null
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

/// Resolves an LSP `workspace/configuration` item section (e.g. `"rust-analyzer"`,
/// `"basedpyright.analysis"`, or `None`) against plugin-supplied `[lsp.settings]`.
pub(crate) fn resolve_configuration_section(settings: &Value, section: Option<&str>) -> Value {
    let Some(section) = section.map(str::trim).filter(|s| !s.is_empty()) else {
        return if settings.is_object() {
            settings.clone()
        } else {
            json!({})
        };
    };

    if let Some(exact) = settings.get(section) {
        return exact.clone();
    }

    let mut cur = settings;
    for part in section.split('.') {
        if let Some(next) = cur.get(part) {
            cur = next;
        } else {
            return json!({});
        }
    }
    cur.clone()
}
