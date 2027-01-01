# yare Plugins

`yare` core does **not** auto-probe or auto-start language servers. Language intelligence (LSP completion, hover, go-to-definition, diagnostics, formatting, semantic highlighting, and semantic code folding) is provided strictly by user-installed plugins.

## Ready-to-Use Official Plugins

Open the **Extensions** panel (`Ctrl+Shift+X`) inside `yare` to 1-click install any of the official plugins (or copy a folder from `plugins/examples/`):

| Plugin ID | Languages | Language Server | Features |
| :--- | :--- | :--- | :--- |
| `rust-analyzer` | Rust (`.rs`) | `rust-analyzer` | Completion, Diagnostics, Hover, Goto, Format, Semantic Tokens, Folding |
| `clangd` | C / C++ (`.c`, `.h`, `.cpp`, `.hpp`, ...) | `clangd --background-index --clang-tidy` | Completion, clang-tidy Diagnostics, Hover, Goto, Format, Semantic Tokens, Folding |
| `gopls` | Go (`.go`) | `gopls` (`semanticTokens = true`, `staticcheck = true`) | Completion, Diagnostics, Hover, Goto, gofmt, Semantic Tokens, Go Folding |
| `python-basedpyright` | Python (`.py`, `.pyi`, `.pyw`) | `basedpyright-langserver --stdio` (fallback: `pyright-langserver`, `pylsp`) | Type Diagnostics, Completion, Hover, Goto, Semantic Tokens, Folding |
| `markdown-marksman` | Markdown (`.md`, `.markdown`, `.mdx`, `.mkd`) | `marksman server` | Heading/Wiki-link Completion, Cross-doc Goto, Broken-link Diagnostics, Folding |
| `typescript` | TS / JS / TSX / JSX | `typescript-language-server --stdio` | Completion, Type Diagnostics, Hover, Goto, Format, Semantic Tokens |

## Plugin Directories

- **Windows**: `%APPDATA%\yare\plugins\<plugin-id>\plugin.toml`
- **Linux**: `~/.config/yare/plugins/<plugin-id>/plugin.toml`
- **Per-workspace**: `<workspace>\.yare\plugins\<plugin-id>\plugin.toml`

Editing and saving any `plugin.toml` inside `yare` automatically hot-reloads plugins and refreshes open tabs.

## Custom Declarative Highlighting (`[highlight]`)

Plugins can also declare optional lexical highlighting rules in `plugin.toml` that take priority over `yare`'s built-in syntax layer (in addition to LSP `textDocument/semanticTokens/full`, which always takes highest priority):

```toml
[highlight]
line_comments = ["//"]
block_comment = ["/*", "*/"]
string_delimiters = ["\"", "`"]
keywords = ["func", "return", "defer", "go"]
types = ["int", "string", "error"]
constants = ["true", "false", "nil"]

[[highlight.prefix_rules]]
prefix = "@"
scope = "attribute"
```
