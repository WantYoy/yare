# yare

**yare** is a lightweight, remote-first native code editor targeting Windows (and runnable on Linux), built with **Rust**, **egui/eframe (OpenGL/Glow)**, and the **[SweetEditor](https://github.com/FinalScave/SweetEditor)** C++17 editor core.

## Why yare?

- **Zero Local Code/Build Cache**: All files are opened directly over SFTP into RAM and saved back to the remote Linux host; all builds, tests, dependencies, and interactive shells run inside remote PTY sessions. Nothing lands on your local Windows disk except a tiny `%APPDATA%\yare\config.toml` (< 4 KB, never storing passwords).
- **Fast Startup & Low Memory**: Native Rust binary statically linking SweetEditor's C++17 engine—no Electron, no WebView2, no local browser cache.
- **Industrial-Grade Editing Core**: Powered by SweetEditor's Piece Table, incremental layout, viewport clipping, Undo/Redo, Find/Replace, IME positioning, and Tree-sitter syntax highlighting across 10 languages with exact UTF-16 column mapping for CJK/Emoji.
- **Hybrid Progressive Remote Architecture**: Phase 1 works on any SSH server out-of-the-box via pure Rust `russh` + `russh-sftp` + SSH PTY (zero remote deployment). All remote operations sit behind the async `RemoteBackend` trait so Phase 2 can plug in a single-binary Rust `yare-agent` for remote LSP and inotify file watching.

## Workspace Layout

| Crate | Purpose |
|---|---|
| `vendor/SweetEditor` | Upstream SweetEditor C++17 core submodule (MIT) |
| `crates/sweeteditor-sys` | CMake static build + raw C ABI FFI (`sweeteditor_static`) |
| `crates/sweeteditor` | Safe Rust RAII wrapper + CoreProtocol binary encoder/decoder |
| `crates/yare-remote` | `RemoteBackend` trait, `russh`/SFTP/PTY client, `~/.ssh/config` importer, `config.toml` persistence |
| `crates/yare-syntax` | Tree-sitter multi-language highlighter with UTF-8 -> UTF-16 column conversion |
| `crates/yare-app` | Native desktop client (`yare.exe` / `yare`) with SweetEditor renderer, file tree, tabs, Quick Run & VT100 terminal |
| `packaging/windows` | NSIS installer (`yare.nsi`) and icon assets |

## Building & Testing Locally

```bash
git clone --recursive git@github.com:WantYoy/yare.git
cd yare

# Run all unit tests + in-process SSH/SFTP/PTY integration tests
cargo test --workspace

# Launch yare natively
cargo run -p yare-app
```

## Windows Packaging (GitHub Actions)

Pushing to `main` or tagging a release (`git tag v0.1.0 && git push --tags`) triggers [`.github/workflows/build-windows.yml`](.github/workflows/build-windows.yml):

1. Runs Linux test & `clippy` verification.
2. Compiles `yare.exe` on `windows-latest` (MSVC x86_64) with statically linked SweetEditor core.
3. Packages `yare-setup-x86_64.exe` (standard Windows NSIS installer) and `yare-portable-x86_64.exe` as downloadable Workflow Artifacts (and attaches them to GitHub Releases on `v*` tags).

## Keyboard Shortcuts

- `Ctrl+S` — Save active file directly to remote host
- `Ctrl+F` / `Ctrl+H` — Find / Replace
- `Ctrl+Z` / `Ctrl+Y` — Undo / Redo
- `F5` / `Ctrl+Shift+R` — Open Quick Run remote command palette (`{file}`, `{dir}`, `{root}`)
- `` Ctrl+` `` — Toggle remote PTY terminal panel
- `Ctrl+W` — Close current tab
- `Ctrl+Scroll` — Zoom editor font size
