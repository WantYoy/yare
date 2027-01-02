# Python (SweetLine)

SweetLine incremental syntax highlighting and editor configuration for Python (.py, .pyi, .pyw).

## Features

- Incremental UTF-16 syntax highlighting powered by **SweetLine** (C++17)
- Automatic color bridging with any active `.yare` or VS Code `.vsix` theme
- Language configuration (comment toggling, bracket matching, auto-closing pairs, `# region` / `# endregion`)
- Declarative code folding (`""" … """` / `''' … '''` docstrings, `import …` / `from …` groups, `# …` comment blocks, balanced `()`/`[]`/`{}`, and indentation blocks)
- Zero local disk cache — works identically on local files and remote SSH / Relay hosts

## Supported Files

- **python**: `.py`, `.pyi`, `.pyw`

## Bundled Grammars

- `syntaxes/python.json` (`sweetline` / `python`)

## Connecting a Language Server (LSP)

This package focuses on fast syntax highlighting and editor rules without forcing an LSP binary. To enable code completion, go-to-definition, hover, and diagnostics (running directly on your remote cloud host when connected), open the **LSP & Remote** tab on this page and bind your preferred language server command (for example `rust-analyzer`, `clangd`, `gopls`, `basedpyright-langserver --stdio`, or `marksman server`).
