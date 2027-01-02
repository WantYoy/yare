# Markdown (SweetLine)

SweetLine incremental syntax highlighting for Markdown (.md, .markdown, .mdown, .mkd, .mdx) with automatic embedded code-block highlighting for installed SweetLine languages.

## Features

- Incremental UTF-16 syntax highlighting powered by **SweetLine** (C++17)
- Automatic color bridging with any active `.yare` or VS Code `.vsix` theme
- Language configuration (HTML comment toggling, bracket matching, auto-closing pairs, `<!-- #region -->` / `<!-- #endregion -->`)
- Declarative code folding (ATX `#`..`######` heading hierarchy, opaque ```` ``` ````/`~~~` fenced code blocks, `<!-- … -->` HTML comments, and indented lists)
- Zero local disk cache — works identically on local files and remote SSH / Relay hosts

## Supported Files

- **markdown**: `.md`, `.markdown`, `.mdown`, `.mkd`, `.mdx`

## Bundled Grammars

- `syntaxes/markdown.json` (`sweetline` / `markdown`)

## Connecting a Language Server (LSP)

This package focuses on fast syntax highlighting and editor rules without forcing an LSP binary. To enable code completion, go-to-definition, hover, and diagnostics (running directly on your remote cloud host when connected), open the **LSP & Remote** tab on this page and bind your preferred language server command (for example `rust-analyzer`, `clangd`, `gopls`, `basedpyright-langserver --stdio`, or `marksman server`).
