# Rust (SweetLine)

SweetLine incremental syntax highlighting and editor configuration for Rust (.rs).

## Features

- Incremental UTF-16 syntax highlighting powered by **SweetLine** (C++17)
- Automatic color bridging with any active `.yare` or VS Code `.vsix` theme
- Language configuration (comment toggling, bracket matching, auto-closing pairs, `// #region` / `// #endregion`)
- Declarative code folding (`/* … */` nested block comments, `use …` import groups, `//! …` / `/// …` / `// …` comment blocks, and balanced `{}`/`[]`/`()` blocks)
- Zero local disk cache — works identically on local files and remote SSH / Relay hosts

## Supported Files

- **rust**: `.rs`

## Bundled Grammars

- `syntaxes/rust.json` (`sweetline` / `rust`)

## Connecting a Language Server (LSP)

This package focuses on fast syntax highlighting and editor rules without forcing an LSP binary. To enable code completion, go-to-definition, hover, and diagnostics (running directly on your remote cloud host when connected), open the **LSP & Remote** tab on this page and bind your preferred language server command (for example `rust-analyzer`, `clangd`, `gopls`, `basedpyright-langserver --stdio`, or `marksman server`).
