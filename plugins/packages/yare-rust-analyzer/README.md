# rust-analyzer (yare)

Native **yare** Rust language intelligence plugin powered by `rust-analyzer` over stdio LSP — engineered specifically for **zero-local-cache remote development** as well as local Rust projects.

## Features

- **Code Completion** (`Ctrl+Space`, auto-triggered on `.` and `::`) merged with built-in Rust snippets
- **Go to Definition** (`F12` / `Ctrl+Click`) across workspace crates and standard library
- **Hover Documentation & Types** (`Ctrl+K`)
- **Live Cargo Diagnostics** (`checkOnSave`, `procMacro`, and `buildScripts` enabled) shown inline and in the Problems panel
- **Document Formatting** (`Shift+Alt+F`) via `rustfmt`
- **Semantic Syntax Highlighting** layered dynamically over your active `.yare` / `.vsix` theme
- **Semantic Code Folding** powered by `rust-analyzer` folding ranges

## Zero-Local-Cache Remote Cloud Setup

Unlike VS Code, **yare does NOT install a Node.js extension host on your cloud server**:

1. Import `yare-rust-analyzer.yare` into your local `yare` client (drag & drop or `Ctrl+Shift+X` -> `Import`).
2. Ensure `rust-analyzer` is installed on your **remote cloud Linux host** (or click **Install Server on Remote** above / in the `LSP & Remote` tab):

```bash
rustup component add rust-analyzer
which rust-analyzer || rustup which rust-analyzer
```

3. Connect to your remote host via SSH or Relay Tunnel and open any `.rs` file inside a Cargo workspace (`Cargo.toml`). `yare` spawns `rust-analyzer` directly on the cloud host so all Cargo indexes and build artifacts stay on the server.

## Pairing with Syntax Highlighting

This plugin intentionally omits syntax grammars so it pairs cleanly with `yare-sweetline-rust.yare` (or any TextMate Rust grammar) with **zero highlighter conflicts**:

- `yare-sweetline-rust.yare` -> instant incremental syntax highlighting on file open
- `yare-rust-analyzer.yare` -> full LSP intelligence + semantic token overlay + Rust snippets

## Included Rust Snippets

`fn`, `pfn`, `afn`, `struct`, `enum`, `impl`, `trait`, `match`, `iflet`, `test`, `tmod`, `derive`, `println`, `eprintln`, `dbg`, `allow`
