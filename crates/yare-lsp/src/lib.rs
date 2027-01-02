pub mod client;
pub mod framing;
pub mod transport;
pub mod types;

pub use client::LspClient;
pub use framing::{LspFrameDecoder, encode_lsp_message};
pub use transport::LspTransport;
pub use types::{
    LspCallHierarchyCall, LspCallHierarchyItem, LspCodeAction, LspCodeLens, LspColor,
    LspColorInfo, LspCompletionItem, LspContentChange, LspDiagnostic, LspDiagnosticRelated,
    LspDocumentDiagnosticReport, LspDocumentHighlight, LspDocumentHighlightKind, LspDocumentLink,
    LspDocumentSymbol, LspEvent, LspFileChangeType, LspFoldingRange, LspHover, LspInlayHint,
    LspInlayHintKind, LspLocation, LspParameterInfo, LspParameterLabel, LspPosition,
    LspPrepareRename, LspProgress, LspProgressKind, LspRange, LspRefreshKind, LspSemanticToken,
    LspSemanticTokensDeltaResponse, LspSemanticTokensEdit, LspSemanticTokensLegend, LspSeverity,
    LspSignatureHelp, LspSignatureInfo, LspTextDocumentSyncKind, LspTextEdit, LspWorkspaceEdit,
    LspWorkspaceFolder, LspWorkspaceSymbol, apply_semantic_tokens_edits, apply_text_edits_to_string,
    decode_semantic_tokens, decode_semantic_tokens_u32, path_to_uri, strip_snippet_placeholders,
    uri_to_path,
};

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use tokio::sync::mpsc;
    use yare_remote::StdioEvent;

    use super::*;

    #[test]
    fn uri_roundtrip_handles_posix_windows_spaces_and_cjk() {
        let posix = "/home/dev/my project/你好.rs";
        let uri = path_to_uri(posix, true);
        assert_eq!(uri, "file:///home/dev/my%20project/%E4%BD%A0%E5%A5%BD.rs");
        assert_eq!(uri_to_path(&uri, true), posix);

        let win = r"C:\Users\dev\my app\main.py";
        let wuri = path_to_uri(win, false);
        assert_eq!(wuri, "file:///C:/Users/dev/my%20app/main.py");
        let back = uri_to_path(&wuri, false);
        assert!(back.ends_with("main.py") && back.contains("my app"));
    }

    #[test]
    fn strips_lsp_snippet_placeholders_cleanly() {
        assert_eq!(
            strip_snippet_placeholders("println!(\"${1:hello}\", ${2:arg})$0"),
            "println!(\"hello\", arg)"
        );
        assert_eq!(
            strip_snippet_placeholders("fn ${1:name}($2) -> ${3|Result,Option|} {$0}"),
            "fn name() -> Result {}"
        );
    }

    #[test]
    fn apply_text_edits_to_string_handles_utf16_cjk_and_multi_edits() {
        let src = "let 你好 = 1;\nlet count = 你好 + 2;\n";
        let edits = vec![
            LspTextEdit {
                range: LspRange {
                    start: LspPosition { line: 0, character: 4 },
                    end: LspPosition { line: 0, character: 6 },
                },
                new_text: "value".into(),
            },
            LspTextEdit {
                range: LspRange {
                    start: LspPosition { line: 1, character: 12 },
                    end: LspPosition { line: 1, character: 14 },
                },
                new_text: "value".into(),
            },
        ];
        assert_eq!(
            apply_text_edits_to_string(src, &edits),
            "let value = 1;\nlet count = value + 2;\n"
        );
    }

    #[test]
    fn apply_semantic_tokens_edits_and_color_argb_work() {
        let mut buf = vec![0, 0, 3, 0, 0, 0, 4, 5, 1, 5, 2, 2, 4, 2, 2];
        apply_semantic_tokens_edits(
            &mut buf,
            &[
                LspSemanticTokensEdit {
                    start: 5,
                    delete_count: 5,
                    data: vec![0, 4, 7, 3, 0],
                },
                LspSemanticTokensEdit {
                    start: 15,
                    delete_count: 0,
                    data: vec![1, 0, 2, 0, 0],
                },
            ],
        );
        assert_eq!(
            buf,
            vec![0, 0, 3, 0, 0, 0, 4, 7, 3, 0, 2, 2, 4, 2, 2, 1, 0, 2, 0, 0]
        );

        let c = LspColor {
            red: 1.0,
            green: 0.5,
            blue: 0.0,
            alpha: 1.0,
        };
        assert_eq!(c.to_argb(), 0xFFFF8000_u32 as i32);
    }

    #[test]
    fn workspace_configuration_resolves_exact_and_dotted_plugin_settings() {
        let settings = json!({
            "rust-analyzer": { "check": { "command": "clippy" } },
            "basedpyright": {
                "analysis": { "typeCheckingMode": "standard" }
            }
        });
        assert_eq!(
            client::resolve_configuration_section(&settings, Some("rust-analyzer")),
            json!({ "check": { "command": "clippy" } })
        );
        assert_eq!(
            client::resolve_configuration_section(&settings, Some("basedpyright.analysis")),
            json!({ "typeCheckingMode": "standard" })
        );
        assert_eq!(
            client::resolve_configuration_section(&settings, Some("unknown.section")),
            json!({})
        );
    }

    #[test]
    fn frame_decoder_handles_fragmented_and_batched_chunks() {
        let m1 = encode_lsp_message(&json!({"jsonrpc": "2.0", "id": 1, "result": {}})).unwrap();
        let m2 = encode_lsp_message(&json!({"jsonrpc": "2.0", "method": "exit"})).unwrap();
        let mut combined = Vec::new();
        combined.extend_from_slice(&m1);
        combined.extend_from_slice(&m2);

        let mut dec = LspFrameDecoder::default();
        let mut out = Vec::new();
        for chunk in combined.chunks(5) {
            dec.push(chunk);
            while let Some(v) = dec.next_message().unwrap() {
                out.push(v);
            }
        }
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["id"], 1);
        assert_eq!(out[1]["method"], "exit");
    }

    #[tokio::test]
    async fn full_lsp_lifecycle_against_mock_server() {
        let (stdin_tx, mut server_in_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (server_out_tx, stdout_rx) = mpsc::unbounded_channel::<StdioEvent>();
        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<LspEvent>();

        // In-process mock LSP server exercising initialize, server->client request, diagnostics,
        // completion, hover, definition, formatting, and shutdown.
        let mock_server = tokio::spawn(async move {
            let mut dec = LspFrameDecoder::default();
            let send = |tx: &mpsc::UnboundedSender<StdioEvent>, val: &Value| {
                let bytes = encode_lsp_message(val).unwrap();
                let _ = tx.send(StdioEvent::Stdout(bytes));
            };

            'outer: while let Some(chunk) = server_in_rx.recv().await {
                dec.push(&chunk);
                while let Ok(Some(msg)) = dec.next_message() {
                    let Some(method) = msg.get("method").and_then(Value::as_str) else {
                        continue;
                    };
                    let id = msg.get("id").cloned();
                    match method {
                        "initialize" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "capabilities": {
                                            "textDocumentSync": {
                                                "openClose": true,
                                                "change": 2,
                                                "save": { "includeText": false }
                                            },
                                            "completionProvider": {
                                                "triggerCharacters": [".", ":"],
                                                "resolveProvider": true
                                            },
                                            "hoverProvider": true,
                                            "signatureHelpProvider": {
                                                "triggerCharacters": ["(", ","],
                                                "retriggerCharacters": [","]
                                            },
                                            "definitionProvider": true,
                                            "implementationProvider": true,
                                            "typeDefinitionProvider": true,
                                            "referencesProvider": true,
                                            "documentHighlightProvider": true,
                                            "documentSymbolProvider": true,
                                            "workspaceSymbolProvider": true,
                                            "documentLinkProvider": { "resolveProvider": true },
                                            "codeLensProvider": { "resolveProvider": true },
                                            "executeCommandProvider": { "commands": ["mock.runTest"] },
                                            "inlayHintProvider": true,
                                            "codeActionProvider": { "resolveProvider": true },
                                            "renameProvider": { "prepareProvider": true },
                                            "documentFormattingProvider": true,
                                            "documentRangeFormattingProvider": true,
                                            "documentOnTypeFormattingProvider": {
                                                "firstTriggerCharacter": "}",
                                                "moreTriggerCharacter": [";", "\n"]
                                            },
                                            "colorProvider": true,
                                            "selectionRangeProvider": true,
                                            "callHierarchyProvider": true,
                                            "foldingRangeProvider": true,
                                            "diagnosticProvider": {
                                                "identifier": "mock-pull",
                                                "interFileDependencies": false,
                                                "workspaceDiagnostics": false
                                            },
                                            "semanticTokensProvider": {
                                                "legend": {
                                                    "tokenTypes": ["keyword", "function", "variable", "type"],
                                                    "tokenModifiers": ["declaration", "readonly", "deprecated"]
                                                },
                                                "range": true,
                                                "full": { "delta": true }
                                            },
                                            "workspace": {
                                                "workspaceFolders": {
                                                    "supported": true,
                                                    "changeNotifications": true
                                                }
                                            }
                                        }
                                    }
                                }),
                            );
                        }
                        "initialized" => {
                            // Test server->client request reply handling
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": 999,
                                    "method": "workspace/configuration",
                                    "params": { "items": [{"section": "rust-analyzer"}] }
                                }),
                            );
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": 1000,
                                    "method": "window/workDoneProgress/create",
                                    "params": { "token": "idx-1" }
                                }),
                            );
                        }
                        "textDocument/didOpen" => {
                            let uri = msg["params"]["textDocument"]["uri"].as_str().unwrap();
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "method": "textDocument/publishDiagnostics",
                                    "params": {
                                        "uri": uri,
                                        "diagnostics": [{
                                            "range": {
                                                "start": { "line": 0, "character": 4 },
                                                "end": { "line": 0, "character": 9 }
                                            },
                                            "severity": 1,
                                            "source": "mock-lsp",
                                            "message": "unresolved symbol `hello`",
                                            "relatedInformation": [{
                                                "location": {
                                                    "uri": "file:///workspace/lib.rs",
                                                    "range": {
                                                        "start": { "line": 2, "character": 0 },
                                                        "end": { "line": 2, "character": 10 }
                                                    }
                                                },
                                                "message": "similar symbol defined here"
                                            }]
                                        }]
                                    }
                                }),
                            );
                        }
                        "textDocument/didChange" => {
                            let changes = msg["params"]["contentChanges"].as_array().unwrap();
                            assert!(
                                changes[0].get("range").is_some(),
                                "expected incremental range in didChange: {changes:?}"
                            );
                            let uri = msg["params"]["textDocument"]["uri"].as_str().unwrap();
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "method": "textDocument/publishDiagnostics",
                                    "params": { "uri": uri, "diagnostics": [] }
                                }),
                            );
                        }
                        "workspace/didChangeWorkspaceFolders" => {
                            let added = msg["params"]["event"]["added"].as_array().unwrap();
                            let removed = msg["params"]["event"]["removed"].as_array().unwrap();
                            assert_eq!(added.len(), 1);
                            assert_eq!(added[0]["uri"], "file:///workspace-extra");
                            assert!(removed.is_empty());
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": 2003,
                                    "method": "workspace/codeLens/refresh"
                                }),
                            );
                        }
                        "workspace/didChangeWatchedFiles" => {
                            let changes = msg["params"]["changes"].as_array().unwrap();
                            assert_eq!(changes.len(), 2);
                            assert_eq!(changes[0]["type"], 1);
                            assert_eq!(changes[1]["type"], 3);
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "method": "$/progress",
                                    "params": {
                                        "token": "idx-1",
                                        "value": { "kind": "begin", "title": "Indexing", "percentage": 0 }
                                    }
                                }),
                            );
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "method": "$/progress",
                                    "params": {
                                        "token": "idx-1",
                                        "value": { "kind": "report", "message": "crates", "percentage": 60 }
                                    }
                                }),
                            );
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "method": "$/progress",
                                    "params": {
                                        "token": "idx-1",
                                        "value": { "kind": "end", "message": "done" }
                                    }
                                }),
                            );
                        }
                        "textDocument/rangeFormatting" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "range": msg["params"]["range"],
                                        "newText": "let x = 1;"
                                    }]
                                }),
                            );
                        }
                        "textDocument/diagnostic" => {
                            let prev = msg["params"].get("previousResultId").and_then(Value::as_str);
                            if prev == Some("rev-1") {
                                send(
                                    &server_out_tx,
                                    &json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "result": { "kind": "unchanged", "resultId": "rev-1" }
                                    }),
                                );
                            } else {
                                send(
                                    &server_out_tx,
                                    &json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "result": {
                                            "kind": "full",
                                            "resultId": "rev-1",
                                            "items": [{
                                                "range": {
                                                    "start": { "line": 0, "character": 0 },
                                                    "end": { "line": 0, "character": 3 }
                                                },
                                                "severity": 2,
                                                "source": "mock-pull",
                                                "message": "unused variable"
                                            }]
                                        }
                                    }),
                                );
                            }
                        }
                        "textDocument/completion" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "isIncomplete": false,
                                        "items": [
                                            {
                                                "label": "println!",
                                                "kind": 3,
                                                "detail": "macro_rules! println",
                                                "insertText": "println!(\"${1:msg}\")$0",
                                                "insertTextFormat": 2
                                            },
                                            {
                                                "label": "push_str",
                                                "kind": 2,
                                                "detail": "fn(&mut self, &str)"
                                            }
                                        ]
                                    }
                                }),
                            );
                        }
                        "textDocument/hover" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "contents": {
                                            "kind": "markdown",
                                            "value": "```rust\nfn greet(name: &str)\n```"
                                        }
                                    }
                                }),
                            );
                        }
                        "textDocument/definition" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "targetUri": "file:///workspace/lib.rs",
                                        "targetRange": {
                                            "start": { "line": 10, "character": 0 },
                                            "end": { "line": 10, "character": 12 }
                                        },
                                        "targetSelectionRange": {
                                            "start": { "line": 10, "character": 3 },
                                            "end": { "line": 10, "character": 8 }
                                        }
                                    }]
                                }),
                            );
                        }
                        "textDocument/formatting" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "range": {
                                            "start": { "line": 0, "character": 0 },
                                            "end": { "line": 0, "character": 5 }
                                        },
                                        "newText": "fn ok"
                                    }]
                                }),
                            );
                        }
                        "textDocument/foldingRange" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [
                                        {
                                            "startLine": 0,
                                            "startCharacter": 6,
                                            "endLine": 4,
                                            "kind": "imports",
                                            "collapsedText": "..."
                                        },
                                        { "startLine": 6, "endLine": 18 }
                                    ]
                                }),
                            );
                        }
                        "textDocument/semanticTokens/full" => {
                            // Line 0 col 0 len 3 -> keyword (0), mods=0
                            // Line 0 col 4 len 5 -> function (1), mods=0b101 (declaration|deprecated)
                            // Line 2 col 2 len 4 -> variable (2), mods=0b010 (readonly)
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "resultId": "sem-1",
                                        "data": [
                                            0, 0, 3, 0, 0,
                                            0, 4, 5, 1, 5,
                                            2, 2, 4, 2, 2
                                        ]
                                    }
                                }),
                            );
                        }
                        "textDocument/semanticTokens/full/delta" => {
                            assert_eq!(msg["params"]["previousResultId"], "sem-1");
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "resultId": "sem-2",
                                        "edits": [{
                                            "start": 5,
                                            "deleteCount": 5,
                                            "data": [0, 4, 6, 3, 0]
                                        }]
                                    }
                                }),
                            );
                        }
                        "textDocument/semanticTokens/range" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "data": [1, 2, 4, 2, 0]
                                    }
                                }),
                            );
                        }
                        "textDocument/documentColor" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "range": {
                                            "start": { "line": 0, "character": 10 },
                                            "end": { "line": 0, "character": 17 }
                                        },
                                        "color": { "red": 1.0, "green": 0.0, "blue": 0.5, "alpha": 1.0 }
                                    }]
                                }),
                            );
                        }
                        "textDocument/selectionRange" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "range": { "start": { "line": 0, "character": 4 }, "end": { "line": 0, "character": 9 } },
                                        "parent": {
                                            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 14 } },
                                            "parent": {
                                                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 3, "character": 1 } }
                                            }
                                        }
                                    }]
                                }),
                            );
                        }
                        "textDocument/prepareCallHierarchy" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "name": "greet",
                                        "kind": 12,
                                        "detail": "crate::greet",
                                        "uri": "file:///workspace/main.rs",
                                        "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 3, "character": 1 } },
                                        "selectionRange": { "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 8 } }
                                    }]
                                }),
                            );
                        }
                        "callHierarchy/incomingCalls" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "from": {
                                            "name": "main",
                                            "kind": 12,
                                            "uri": "file:///workspace/main.rs",
                                            "range": { "start": { "line": 10, "character": 0 }, "end": { "line": 15, "character": 1 } },
                                            "selectionRange": { "start": { "line": 10, "character": 3 }, "end": { "line": 10, "character": 7 } }
                                        },
                                        "fromRanges": [{ "start": { "line": 11, "character": 4 }, "end": { "line": 11, "character": 9 } }]
                                    }]
                                }),
                            );
                        }
                        "callHierarchy/outgoingCalls" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "to": {
                                            "name": "format_name",
                                            "kind": 12,
                                            "uri": "file:///workspace/lib.rs",
                                            "range": { "start": { "line": 2, "character": 0 }, "end": { "line": 4, "character": 1 } },
                                            "selectionRange": { "start": { "line": 2, "character": 3 }, "end": { "line": 2, "character": 14 } }
                                        },
                                        "fromRanges": [{ "start": { "line": 1, "character": 4 }, "end": { "line": 1, "character": 15 } }]
                                    }]
                                }),
                            );
                        }
                        "textDocument/onTypeFormatting" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 4 } },
                                        "newText": "    }"
                                    }]
                                }),
                            );
                            // Also verify server-initiated workspace/*/refresh handling!
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": 2001,
                                    "method": "workspace/semanticTokens/refresh"
                                }),
                            );
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": 2002,
                                    "method": "workspace/inlayHint/refresh"
                                }),
                            );
                        }
                        "completionItem/resolve" => {
                            let mut item = msg["params"].clone();
                            item["additionalTextEdits"] = json!([{
                                "range": {
                                    "start": { "line": 0, "character": 0 },
                                    "end": { "line": 0, "character": 0 }
                                },
                                "newText": "use std::collections::HashMap;\n"
                            }]);
                            send(
                                &server_out_tx,
                                &json!({ "jsonrpc": "2.0", "id": id, "result": item }),
                            );
                        }
                        "textDocument/inlayHint" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [
                                        {
                                            "position": { "line": 0, "character": 9 },
                                            "label": ": i32",
                                            "kind": 1
                                        },
                                        {
                                            "position": { "line": 1, "character": 6 },
                                            "label": [{ "value": "name" }, { "value": ": " }],
                                            "kind": 2,
                                            "paddingRight": true
                                        }
                                    ]
                                }),
                            );
                        }
                        "textDocument/documentHighlight" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [
                                        {
                                            "range": {
                                                "start": { "line": 0, "character": 4 },
                                                "end": { "line": 0, "character": 9 }
                                            },
                                            "kind": 3
                                        },
                                        {
                                            "range": {
                                                "start": { "line": 2, "character": 8 },
                                                "end": { "line": 2, "character": 13 }
                                            },
                                            "kind": 2
                                        }
                                    ]
                                }),
                            );
                        }
                        "textDocument/signatureHelp" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "signatures": [{
                                            "label": "fn greet(name: &str, count: usize)",
                                            "parameters": [
                                                { "label": [9, 19], "documentation": "Recipient name" },
                                                { "label": [21, 33], "documentation": "Repeat count" }
                                            ]
                                        }],
                                        "activeSignature": 0,
                                        "activeParameter": 1
                                    }
                                }),
                            );
                        }
                        "textDocument/references" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [
                                        {
                                            "uri": "file:///workspace/main.rs",
                                            "range": { "start": { "line": 0, "character": 4 }, "end": { "line": 0, "character": 9 } }
                                        },
                                        {
                                            "uri": "file:///workspace/lib.rs",
                                            "range": { "start": { "line": 3, "character": 2 }, "end": { "line": 3, "character": 7 } }
                                        }
                                    ]
                                }),
                            );
                        }
                        "textDocument/implementation" | "textDocument/typeDefinition" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "uri": "file:///workspace/impl.rs",
                                        "range": { "start": { "line": 5, "character": 0 }, "end": { "line": 5, "character": 10 } }
                                    }]
                                }),
                            );
                        }
                        "textDocument/documentSymbol" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "name": "App",
                                        "kind": 23,
                                        "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 10, "character": 1 } },
                                        "selectionRange": { "start": { "line": 0, "character": 7 }, "end": { "line": 0, "character": 10 } },
                                        "children": [{
                                            "name": "run",
                                            "kind": 6,
                                            "range": { "start": { "line": 2, "character": 4 }, "end": { "line": 5, "character": 5 } },
                                            "selectionRange": { "start": { "line": 2, "character": 7 }, "end": { "line": 2, "character": 10 } }
                                        }]
                                    }]
                                }),
                            );
                        }
                        "textDocument/codeAction" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "title": "Import std::io::Result",
                                        "kind": "quickfix",
                                        "isPreferred": true,
                                        "data": { "fixId": 1 }
                                    }]
                                }),
                            );
                        }
                        "codeAction/resolve" => {
                            let mut act = msg["params"].clone();
                            act["edit"] = json!({
                                "changes": {
                                    "file:///workspace/main.rs": [{
                                        "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                                        "newText": "use std::io::Result;\n"
                                    }]
                                }
                            });
                            send(
                                &server_out_tx,
                                &json!({ "jsonrpc": "2.0", "id": id, "result": act }),
                            );
                        }
                        "textDocument/prepareRename" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "range": { "start": { "line": 0, "character": 4 }, "end": { "line": 0, "character": 9 } },
                                        "placeholder": "hello"
                                    }
                                }),
                            );
                        }
                        "textDocument/rename" => {
                            let new_name = msg["params"]["newName"].as_str().unwrap();
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "documentChanges": [{
                                            "textDocument": { "uri": "file:///workspace/main.rs", "version": 2 },
                                            "edits": [{
                                                "range": { "start": { "line": 0, "character": 4 }, "end": { "line": 0, "character": 9 } },
                                                "newText": new_name
                                            }]
                                        }]
                                    }
                                }),
                            );
                        }
                        "workspace/symbol" => {
                            let query = msg["params"]["query"].as_str().unwrap_or("");
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "name": format!("App_{query}"),
                                        "kind": 23,
                                        "containerName": "yare",
                                        "location": {
                                            "uri": "file:///workspace/app.rs",
                                            "range": {
                                                "start": { "line": 12, "character": 4 },
                                                "end": { "line": 12, "character": 10 }
                                            }
                                        }
                                    }]
                                }),
                            );
                        }
                        "textDocument/documentLink" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "range": {
                                            "start": { "line": 0, "character": 7 },
                                            "end": { "line": 0, "character": 26 }
                                        },
                                        "data": { "id": 42 }
                                    }]
                                }),
                            );
                        }
                        "documentLink/resolve" => {
                            let mut link = msg["params"].clone();
                            link["target"] = json!("https://example.com/docs");
                            link["tooltip"] = json!("Open docs");
                            send(
                                &server_out_tx,
                                &json!({ "jsonrpc": "2.0", "id": id, "result": link }),
                            );
                        }
                        "textDocument/codeLens" => {
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": [{
                                        "range": {
                                            "start": { "line": 1, "character": 0 },
                                            "end": { "line": 1, "character": 10 }
                                        },
                                        "data": { "test": "test_one" }
                                    }]
                                }),
                            );
                        }
                        "codeLens/resolve" => {
                            let mut lens = msg["params"].clone();
                            lens["command"] = json!({
                                "title": "Run Test",
                                "command": "mock.runTest",
                                "arguments": ["test_one"]
                            });
                            send(
                                &server_out_tx,
                                &json!({ "jsonrpc": "2.0", "id": id, "result": lens }),
                            );
                        }
                        "workspace/executeCommand" => {
                            let cmd = msg["params"]["command"].as_str().unwrap_or("");
                            send(
                                &server_out_tx,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": { "ran": cmd }
                                }),
                            );
                        }
                        "shutdown" => {
                            send(
                                &server_out_tx,
                                &json!({ "jsonrpc": "2.0", "id": id, "result": null }),
                            );
                        }
                        "exit" => break 'outer,
                        _ => {}
                    }
                }
            }
            let _ = server_out_tx.send(StdioEvent::Exited(Some(0)));
        });

        let transport = LspTransport::from_channels(stdin_tx, stdout_rx);
        let client = LspClient::start(
            transport,
            "file:///workspace",
            vec![LspWorkspaceFolder {
                uri: "file:///workspace".into(),
                name: "workspace".into(),
            }],
            "mock-lsp".to_string(),
            None,
            Some(json!({
                "rust-analyzer": { "check": { "command": "clippy" } },
                "basedpyright": { "analysis": { "typeCheckingMode": "standard" } }
            })),
            Vec::new(),
            event_tx,
        )
        .await
        .unwrap();

        assert_eq!(client.trigger_characters(), &[".", ":"]);
        assert_eq!(client.sync_kind(), LspTextDocumentSyncKind::Incremental);
        assert!(client.supports_incremental_sync());
        assert!(!client.save_include_text());
        assert!(client.supports_range_formatting());
        assert!(client.supports_pull_diagnostics());

        client
            .did_open("file:///workspace/main.rs", "rust", 1, "let hello = 1;\n")
            .unwrap();

        // Diagnostics notification arrives with `relatedInformation`
        let ev = tokio::time::timeout(std::time::Duration::from_secs(2), event_rx.recv())
            .await
            .unwrap()
            .unwrap();
        match ev {
            LspEvent::Diagnostics { uri, diagnostics } => {
                assert_eq!(uri, "file:///workspace/main.rs");
                assert_eq!(diagnostics.len(), 1);
                assert_eq!(diagnostics[0].severity, LspSeverity::Error);
                assert!(diagnostics[0].message.contains("unresolved"));
                assert_eq!(diagnostics[0].related.len(), 1);
                assert_eq!(
                    diagnostics[0].related[0].location.uri,
                    "file:///workspace/lib.rs"
                );
                assert_eq!(diagnostics[0].related[0].location.range.start.line, 2);
                assert!(diagnostics[0].related[0].message.contains("similar symbol"));
            }
            other => panic!("expected Diagnostics, got {other:?}"),
        }

        // Incremental didChange delta sync
        client
            .did_change_incremental(
                "file:///workspace/main.rs",
                2,
                &[LspContentChange::incremental(
                    LspRange {
                        start: LspPosition { line: 0, character: 4 },
                        end: LspPosition { line: 0, character: 9 },
                    },
                    "world",
                )],
            )
            .unwrap();
        let ev2 = tokio::time::timeout(std::time::Duration::from_secs(2), event_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(ev2, LspEvent::Diagnostics { diagnostics, .. } if diagnostics.is_empty()));

        // Watched files notification + $/progress begin -> report -> end
        client
            .did_change_watched_files(&[
                (
                    "file:///workspace/new_mod.rs".into(),
                    LspFileChangeType::Created,
                ),
                (
                    "file:///workspace/old_mod.rs".into(),
                    LspFileChangeType::Deleted,
                ),
            ])
            .unwrap();
        let mut progress_kinds = Vec::new();
        for _ in 0..3 {
            let pev = tokio::time::timeout(std::time::Duration::from_secs(2), event_rx.recv())
                .await
                .unwrap()
                .unwrap();
            match pev {
                LspEvent::Progress(p) => {
                    assert_eq!(p.token, "idx-1");
                    progress_kinds.push((p.kind, p.percentage));
                }
                other => panic!("expected Progress, got {other:?}"),
            }
        }
        assert_eq!(
            progress_kinds,
            vec![
                (LspProgressKind::Begin, Some(0)),
                (LspProgressKind::Report, Some(60)),
                (LspProgressKind::End, None),
            ]
        );

        // LSP 3.17 Pull Diagnostics (`full` -> `unchanged`)
        let pull1 = client
            .document_diagnostic("file:///workspace/main.rs", None)
            .await
            .unwrap()
            .unwrap();
        match pull1 {
            LspDocumentDiagnosticReport::Full { result_id, items } => {
                assert_eq!(result_id.as_deref(), Some("rev-1"));
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].message, "unused variable");
            }
            other => panic!("expected Full report, got {other:?}"),
        }
        let pull2 = client
            .document_diagnostic("file:///workspace/main.rs", Some("rev-1"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            pull2,
            LspDocumentDiagnosticReport::Unchanged {
                result_id: Some("rev-1".into())
            }
        );

        // Range formatting (`textDocument/rangeFormatting`)
        let range_edits = client
            .format_range(
                "file:///workspace/main.rs",
                LspRange {
                    start: LspPosition { line: 0, character: 0 },
                    end: LspPosition { line: 0, character: 10 },
                },
                4,
                true,
            )
            .await
            .unwrap();
        assert_eq!(range_edits.len(), 1);
        assert_eq!(range_edits[0].new_text, "let x = 1;");

        // Completion (including snippet placeholder stripping & lazy completionItem/resolve auto-import)
        let items = client
            .completion("file:///workspace/main.rs", 0, 4, None)
            .await
            .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].insert_text, "println!(\"msg\")");
        assert_eq!(
            items[0].raw_snippet.as_deref(),
            Some("println!(\"${1:msg}\")$0")
        );
        assert!(client.supports_completion_resolve());
        let resolved_item = client
            .resolve_completion_item(items[0].raw_item.as_ref().unwrap())
            .await
            .unwrap();
        assert_eq!(resolved_item.additional_text_edits.len(), 1);
        assert!(resolved_item.additional_text_edits[0].new_text.contains("HashMap"));

        // Inlay hints (`textDocument/inlayHint`)
        assert!(client.supports_inlay_hint());
        let hints = client
            .inlay_hints(
                "file:///workspace/main.rs",
                LspRange {
                    start: LspPosition { line: 0, character: 0 },
                    end: LspPosition { line: 10, character: 0 },
                },
            )
            .await
            .unwrap();
        assert_eq!(hints.len(), 2);
        assert_eq!(hints[0].label, ": i32");
        assert_eq!(hints[1].label, "name: ");
        assert!(hints[1].padding_right);

        // Document highlights (`textDocument/documentHighlight`)
        assert!(client.supports_document_highlight());
        let dhs = client
            .document_highlights("file:///workspace/main.rs", 0, 5)
            .await
            .unwrap();
        assert_eq!(dhs.len(), 2);
        assert_eq!(dhs[0].kind, LspDocumentHighlightKind::Write);
        assert_eq!(dhs[1].kind, LspDocumentHighlightKind::Read);

        // Signature help (`textDocument/signatureHelp`)
        assert!(client.supports_signature_help());
        let sig = client
            .signature_help("file:///workspace/main.rs", 0, 15, Some(","), true)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sig.active_parameter, 1);
        assert_eq!(sig.signatures[0].parameters.len(), 2);

        // References, Implementation & Type Definition
        let refs = client
            .references("file:///workspace/main.rs", 0, 5, true)
            .await
            .unwrap();
        assert_eq!(refs.len(), 2);
        let impls = client
            .goto_implementation("file:///workspace/main.rs", 0, 5)
            .await
            .unwrap();
        assert_eq!(impls[0].uri, "file:///workspace/impl.rs");
        let tdefs = client
            .goto_type_definition("file:///workspace/main.rs", 0, 5)
            .await
            .unwrap();
        assert_eq!(tdefs[0].uri, "file:///workspace/impl.rs");

        // Document symbols (`textDocument/documentSymbol` hierarchical flattening)
        let syms = client
            .document_symbols("file:///workspace/main.rs")
            .await
            .unwrap();
        assert_eq!(syms.len(), 2);
        assert_eq!(syms[0].name, "App");
        assert_eq!(syms[0].depth, 0);
        assert_eq!(syms[1].name, "run");
        assert_eq!(syms[1].depth, 1);
        assert_eq!(syms[1].container_name.as_deref(), Some("App"));

        // Workspace symbols (`workspace/symbol`)
        assert!(client.supports_workspace_symbol());
        let ws_syms = client.workspace_symbols("Main").await.unwrap();
        assert_eq!(ws_syms.len(), 1);
        assert_eq!(ws_syms[0].name, "App_Main");
        assert_eq!(ws_syms[0].container_name.as_deref(), Some("yare"));
        assert_eq!(ws_syms[0].location.uri, "file:///workspace/app.rs");

        // Document links + lazy `documentLink/resolve`
        assert!(client.supports_document_link());
        assert!(client.supports_document_link_resolve());
        let links = client
            .document_links("file:///workspace/main.rs")
            .await
            .unwrap();
        assert_eq!(links.len(), 1);
        assert!(links[0].target.is_none());
        let resolved_link = client
            .resolve_document_link(links[0].raw_link.as_ref().unwrap())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            resolved_link.target.as_deref(),
            Some("https://example.com/docs")
        );
        assert_eq!(resolved_link.tooltip.as_deref(), Some("Open docs"));

        // CodeLens + lazy `codeLens/resolve` + `workspace/executeCommand`
        assert!(client.supports_code_lens());
        assert!(client.supports_code_lens_resolve());
        assert!(client.supports_execute_command());
        let lenses = client
            .code_lenses("file:///workspace/main.rs")
            .await
            .unwrap();
        assert_eq!(lenses.len(), 1);
        assert!(lenses[0].title.is_none());
        let resolved_lens = client
            .resolve_code_lens(lenses[0].raw_lens.as_ref().unwrap())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(resolved_lens.title.as_deref(), Some("Run Test"));
        assert_eq!(resolved_lens.command.as_deref(), Some("mock.runTest"));
        let exec_res = client
            .execute_command(
                resolved_lens.command.as_deref().unwrap(),
                &resolved_lens.arguments,
            )
            .await
            .unwrap();
        assert_eq!(exec_res["ran"], "mock.runTest");

        // Code actions + lazy `codeAction/resolve`
        let actions = client
            .code_actions(
                "file:///workspace/main.rs",
                LspRange {
                    start: LspPosition { line: 0, character: 4 },
                    end: LspPosition { line: 0, character: 9 },
                },
                &[],
            )
            .await
            .unwrap();
        assert_eq!(actions.len(), 1);
        assert!(actions[0].is_preferred);
        let resolved_act = client
            .resolve_code_action(actions[0].raw_action.as_ref().unwrap())
            .await
            .unwrap()
            .unwrap();
        assert!(resolved_act.edit.is_some());

        // Prepare rename + workspace rename
        let prep = client
            .prepare_rename("file:///workspace/main.rs", 0, 5)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(prep.placeholder.as_deref(), Some("hello"));
        let rename_edit = client
            .rename("file:///workspace/main.rs", 0, 5, "greeting")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rename_edit.changes.len(), 1);
        assert_eq!(rename_edit.changes[0].1[0].new_text, "greeting");

        // Hover
        let hover = client
            .hover("file:///workspace/main.rs", 0, 4)
            .await
            .unwrap()
            .unwrap();
        assert!(hover.contents.contains("fn greet"));

        // Definition (LocationLink)
        let defs = client
            .goto_definition("file:///workspace/main.rs", 0, 4)
            .await
            .unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].uri, "file:///workspace/lib.rs");
        assert_eq!(defs[0].range.start, LspPosition { line: 10, character: 3 });

        // Formatting
        let edits = client
            .format_document("file:///workspace/main.rs", 4, true)
            .await
            .unwrap();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].new_text, "fn ok");

        // Plugin-provided semantic folding ranges (`textDocument/foldingRange`)
        assert!(client.supports_folding_range());
        let folds = client
            .folding_ranges("file:///workspace/main.rs")
            .await
            .unwrap();
        assert_eq!(folds.len(), 2);
        assert_eq!(folds[0].start_line, 0);
        assert_eq!(folds[0].start_character, Some(6));
        assert_eq!(folds[0].end_line, 4);
        assert_eq!(folds[0].end_character, None);
        assert_eq!(folds[0].kind.as_deref(), Some("imports"));
        assert_eq!(folds[0].collapsed_text.as_deref(), Some("..."));
        assert_eq!(folds[1].start_line, 6);
        assert_eq!(folds[1].start_character, None);
        assert_eq!(folds[1].end_line, 18);
        assert_eq!(folds[1].collapsed_text, None);

        // Plugin-provided semantic highlighting (full + delta + range)
        assert!(client.supports_semantic_tokens());
        assert!(client.supports_semantic_tokens_delta());
        assert!(client.supports_semantic_tokens_range());
        let (sem_id, mut raw_sem) = client
            .semantic_tokens_full_raw("file:///workspace/main.rs")
            .await
            .unwrap();
        assert_eq!(sem_id.as_deref(), Some("sem-1"));
        let sem = client.decode_semantic_tokens_raw(&raw_sem);
        assert_eq!(sem.len(), 3);
        assert_eq!((sem[0].line, sem[0].start_char, sem[0].length), (0, 0, 3));
        assert_eq!(sem[0].token_type, "keyword");
        assert_eq!((sem[1].line, sem[1].start_char, sem[1].length), (0, 4, 5));
        assert_eq!(sem[1].token_type, "function");
        assert!(sem[1].modifiers.iter().any(|m| m == "deprecated"));
        assert_eq!((sem[2].line, sem[2].start_char, sem[2].length), (2, 2, 4));
        assert_eq!(sem[2].token_type, "variable");
        assert!(sem[2].modifiers.iter().any(|m| m == "readonly"));

        let delta = client
            .semantic_tokens_full_delta("file:///workspace/main.rs", "sem-1")
            .await
            .unwrap()
            .unwrap();
        match delta {
            LspSemanticTokensDeltaResponse::Delta { result_id, edits } => {
                assert_eq!(result_id.as_deref(), Some("sem-2"));
                apply_semantic_tokens_edits(&mut raw_sem, &edits);
                let patched = client.decode_semantic_tokens_raw(&raw_sem);
                assert_eq!(patched[1].token_type, "type");
                assert_eq!(patched[1].length, 6);
            }
            other => panic!("expected Delta semantic tokens response, got {other:?}"),
        }

        let ranged = client
            .semantic_tokens_range(
                "file:///workspace/main.rs",
                LspRange {
                    start: LspPosition { line: 0, character: 0 },
                    end: LspPosition { line: 10, character: 0 },
                },
            )
            .await
            .unwrap();
        assert_eq!(ranged.len(), 1);
        assert_eq!((ranged[0].line, ranged[0].start_char, ranged[0].length), (1, 2, 4));

        // Document colors (`textDocument/documentColor`)
        assert!(client.supports_document_color());
        let colors = client
            .document_colors("file:///workspace/main.rs")
            .await
            .unwrap();
        assert_eq!(colors.len(), 1);
        assert_eq!(colors[0].color.to_argb(), 0xFFFF0080_u32 as i32);

        // Selection ranges (`textDocument/selectionRange`)
        assert!(client.supports_selection_range());
        let sel_chain = client
            .selection_ranges("file:///workspace/main.rs", 0, 5)
            .await
            .unwrap();
        assert_eq!(sel_chain.len(), 3);
        assert_eq!(sel_chain[0].end.character, 9);
        assert_eq!(sel_chain[2].end.line, 3);

        // Call hierarchy (`prepareCallHierarchy` + `incomingCalls` + `outgoingCalls`)
        assert!(client.supports_call_hierarchy());
        let ch_items = client
            .prepare_call_hierarchy("file:///workspace/main.rs", 0, 4)
            .await
            .unwrap();
        assert_eq!(ch_items.len(), 1);
        assert_eq!(ch_items[0].name, "greet");
        let incoming = client.incoming_calls(&ch_items[0]).await.unwrap();
        assert_eq!(incoming.len(), 1);
        assert_eq!(incoming[0].item.name, "main");
        let outgoing = client.outgoing_calls(&ch_items[0]).await.unwrap();
        assert_eq!(outgoing.len(), 1);
        assert_eq!(outgoing[0].item.name, "format_name");

        // On-type formatting + server-initiated `workspace/*/refresh`
        assert_eq!(client.on_type_formatting_triggers(), &["}", ";", "\n"]);
        let otf = client
            .format_on_type("file:///workspace/main.rs", 0, 4, "}", 4, true)
            .await
            .unwrap();
        assert_eq!(otf.len(), 1);
        assert_eq!(otf[0].new_text, "    }");

        let mut refresh_kinds = Vec::new();
        for _ in 0..2 {
            let rev = tokio::time::timeout(std::time::Duration::from_secs(2), event_rx.recv())
                .await
                .unwrap()
                .unwrap();
            match rev {
                LspEvent::Refresh(k) => refresh_kinds.push(k),
                other => panic!("expected Refresh event, got {other:?}"),
            }
        }
        assert_eq!(
            refresh_kinds,
            vec![LspRefreshKind::SemanticTokens, LspRefreshKind::InlayHints]
        );

        // Dynamic multi-root workspace folder notification (`workspace/didChangeWorkspaceFolders`)
        assert!(client.supports_workspace_folders_change());
        client
            .did_change_workspace_folders(
                &[LspWorkspaceFolder::from_path("/workspace-extra", true)],
                &[],
            )
            .unwrap();
        let wf_ev = tokio::time::timeout(std::time::Duration::from_secs(2), event_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(wf_ev, LspEvent::Refresh(LspRefreshKind::CodeLens)));

        client.shutdown().await;
        let _ = mock_server.await;
    }
}
