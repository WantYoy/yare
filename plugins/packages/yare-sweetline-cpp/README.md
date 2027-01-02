# C/C++ (SweetLine)

SweetLine incremental syntax highlighting and editor configuration for C (.c, .h) and C++ (.cpp, .cc, .cxx, .hpp, .hh, .hxx, .h++, .ipp).

## Features

- Incremental UTF-16 syntax highlighting powered by **SweetLine** (C++17)
- Automatic color bridging with any active `.yare` or VS Code `.vsix` theme
- Language configuration (comment toggling, bracket matching, auto-closing pairs, `// #region` and `#pragma region`)
- Declarative code folding (`/* … */` block comments, `#include …` groups, nested `#if`/`#ifdef`/`#ifndef`..`#endif`, `/// …` & `// …` comment blocks, and balanced `{}`/`()`/`[]` including unindented namespaces)
- Zero local disk cache — works identically on local files and remote SSH / Relay hosts

## Supported Files

- **c**: `.c`, `.h`
- **cpp**: `.cpp`, `.cxx`, `.cc`, `.hpp`, `.hxx`, `.hh`, `.h++`, `.ipp`

## Bundled Grammars

- `syntaxes/c.json` (`sweetline` / `c`)
- `syntaxes/cpp.json` (`sweetline` / `cpp`)

## Connecting a Language Server (LSP)

This package focuses on fast syntax highlighting and editor rules without forcing an LSP binary. To enable code completion, go-to-definition, hover, and diagnostics (running directly on your remote cloud host when connected), open the **LSP & Remote** tab on this page and bind your preferred language server command (for example `rust-analyzer`, `clangd`, `gopls`, `basedpyright-langserver --stdio`, or `marksman server`).
