pub mod client;
pub mod framing;
pub mod transport;
pub mod types;

pub use client::LspClient;
pub use framing::{LspFrameDecoder, encode_lsp_message};
pub use transport::LspTransport;
pub use types::{
    LspCompletionItem, LspDiagnostic, LspEvent, LspFoldingRange, LspHover, LspLocation,
    LspPosition, LspRange, LspSeverity, LspTextEdit, path_to_uri, strip_snippet_placeholders,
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
                                            "completionProvider": { "triggerCharacters": [".", ":"] },
                                            "hoverProvider": true,
                                            "definitionProvider": true,
                                            "documentFormattingProvider": true,
                                            "foldingRangeProvider": true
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
                        }
                        "textDocument/didOpen" | "textDocument/didChange" => {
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
                                            "message": "unresolved symbol `hello`"
                                        }]
                                    }
                                }),
                            );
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
                                        { "startLine": 0, "endLine": 4, "kind": "imports" },
                                        { "startLine": 6, "endLine": 18 }
                                    ]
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
            "mock-lsp".to_string(),
            None,
            Vec::new(),
            event_tx,
        )
        .await
        .unwrap();

        assert_eq!(client.trigger_characters(), &[".", ":"]);
        client
            .did_open("file:///workspace/main.rs", "rust", 1, "let hello = 1;\n")
            .unwrap();

        // Diagnostics notification arrives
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
            }
            other => panic!("expected Diagnostics, got {other:?}"),
        }

        // Completion (including snippet placeholder stripping)
        let items = client
            .completion("file:///workspace/main.rs", 0, 4, None)
            .await
            .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].insert_text, "println!(\"msg\")");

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
        assert_eq!(folds[0].end_line, 4);
        assert_eq!(folds[0].kind.as_deref(), Some("imports"));
        assert_eq!(folds[1].start_line, 6);
        assert_eq!(folds[1].end_line, 18);

        client.shutdown().await;
        let _ = mock_server.await;
    }
}
