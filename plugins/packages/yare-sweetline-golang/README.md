# Go (SweetLine)

SweetLine incremental syntax highlighting and editor configuration for Go (.go, go.mod, go.work, go.sum).

## Features

- Incremental UTF-16 syntax highlighting powered by **SweetLine** (C++17)
- Automatic color bridging with any active `.yare` or VS Code `.vsix` theme
- Language configuration (comment toggling, bracket matching, auto-closing pairs, `// #region` / `// #endregion`)
- Declarative code folding (`/* … */` block comments, `import (… )` and single-line `import …` groups, `// …` comment blocks, and balanced `{}`/`()` blocks across `.go`, `go.mod`, and `go.work`)
- Zero local disk cache — works identically on local files and remote SSH / Relay hosts

## Supported Files

- **go**: `.go`
- **go-mod**: `go.mod`, `go.work`
- **go-sum**: `go.sum`

## Bundled Grammars

- `syntaxes/go.json` (`sweetline` / `go`)
- `syntaxes/go-mod.json` (`sweetline` / `go-mod`)
- `syntaxes/go-sum.json` (`sweetline` / `go-sum`)

## Connecting a Language Server (LSP)

This package focuses on fast syntax highlighting and editor rules without forcing an LSP binary. To enable code completion, go-to-definition, hover, and diagnostics (running directly on your remote cloud host when connected), open the **LSP & Remote** tab on this page and bind your preferred language server command (for example `rust-analyzer`, `clangd`, `gopls`, `basedpyright-langserver --stdio`, or `marksman server`).
