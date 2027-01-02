# yare

**yare** is a lightweight, remote-first native code editor targeting Windows and Linux (with an extensible platform adapter for macOS), built with **Rust**, **GPUI + gpui-component**, and the **[SweetEditor](https://github.com/FinalScave/SweetEditor)** C++17 editor core.

## Why yare?

- **Zero Local Code/Build Cache**: All files are opened directly into RAM and saved back to the remote machine; all builds, tests, dependencies, and interactive shells run remotely. Nothing lands on your local Windows disk except a tiny `%APPDATA%\yare\config.toml`.
- **Works With OR Without Public IP**:
  - **Direct SSH**: Connect straight to any Linux server with a public IP via pure Rust `russh` + SFTP + PTY (zero remote setup).
  - **Relay Tunnel (NAT / No Public IP)**: Connect to cloud desktops, Docker containers, or GPU boxes behind NAT (even with **no `sshd`** and **no root**) through `yare-relay` + `yare-agent` with **X25519 + ChaCha20-Poly1305 End-to-End Encryption**.
- **Fast Startup & Low Memory**: Native Rust binary statically linking SweetEditor's C++17 engine—no Electron, no WebView2, no browser cache.
- **Industrial-Grade Editing Core**: SweetEditor Piece Table, incremental layout, viewport clipping, Undo/Redo, Find/Replace, IME cursor tracking, and Tree-sitter syntax highlighting across 10 languages with exact UTF-16 column mapping for CJK/Emoji.

## Workspace Layout

| Crate | Purpose |
|---|---|
| `vendor/SweetEditor` | Upstream SweetEditor C++17 core submodule (MIT) |
| `crates/sweeteditor-sys` | CMake static build + raw C ABI FFI (`sweeteditor_static`) |
| `crates/sweeteditor` | Safe Rust RAII wrapper + CoreProtocol binary encoder/decoder |
| `crates/yare-protocol` | Shared control messages, MessagePack RPC, and X25519 + ChaCha20-Poly1305 E2EE framing |
| `crates/yare-relay` | Lightweight Axum WebSocket relay server (`yare-relay`) + `/install.sh` & `/bin/*` hosting |
| `crates/yare-agent` | Cross-platform outbound agent (`yare-agent`) for NAT cloud computers (FS + `portable-pty`) |
| `crates/yare-remote` | Unified `RemoteBackend` trait (`SshBackend` + `RelayBackend`), `~/.ssh/config` importer, `config.toml` |
| `crates/yare-syntax` | Tree-sitter multi-language highlighter with UTF-8 -> UTF-16 column conversion |
| `crates/yare-workbench` | GUI-agnostic workbench core (multi-root workspace, SSH/Relay, LSP 3.17, plugin & sandbox orchestration, crash capture) |
| `crates/yare-app` | GPUI desktop client (`yare.exe` / `yare`) with native `SweetEditor` GPU renderer, file tree, tabs, LSP overlays, Quick Run & VT100 terminal |
| `packaging/windows` | NSIS installer (`yare.nsi`) and icon assets |
| `deploy/relay` | `systemd` service unit & Nginx WebSocket proxy snippet |
| `docs/roadmap.md` | Post-MVP polish & future roadmap backlog |

## Connecting a NAT / No-Public-IP Cloud Computer

1. Deploy `yare-relay` on any small public Linux server (see `deploy/relay/`).
2. On your NAT cloud computer (no public IP, no `sshd` required), run:
   ```bash
   curl -fsSL http://<YOUR_RELAY_HOST>/yare-relay/install.sh | sh -s -- --token <YOUR_TOKEN> --name my-cloud-pc
   ```
3. In Windows `yare`, switch the Connect modal to **Relay Tunnel (No Public IP / NAT)**, enter your Relay URL & Token, click **Fetch Online Cloud PCs**, and click **Connect**.

## Building & Testing Locally

```bash
git clone --recursive git@github.com:WantYoy/yare.git
cd yare

# Run all unit tests + in-process SSH/SFTP & Relay/E2EE/PTY integration tests
cargo test --workspace

# Launch yare natively
cargo run -p yare-app
```

## Keyboard Shortcuts

- `Ctrl+S` — Save active file directly to remote host
- `Ctrl+F` / `Ctrl+H` — Find / Replace
- `Ctrl+Z` / `Ctrl+Y` — Undo / Redo
- `F5` / `Ctrl+Shift+R` — Open Quick Run remote command palette (`{file}`, `{dir}`, `{root}`)
- `` Ctrl+` `` — Toggle remote PTY terminal panel
- `Ctrl+W` — Close current tab
- `Ctrl+Scroll` — Zoom editor font size
