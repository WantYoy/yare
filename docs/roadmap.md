# yare — Product Roadmap & Future Polish Backlog

This document tracks post-MVP improvements intentionally deferred so the core product
(Windows editor + Direct SSH + E2EE Relay Tunnel for Linux x86_64 cloud PCs) ships fast
and validates real workflows first.

---

## P1 — Relay & Multi-Platform Agent Hardening

- **Dedicated HTTPS/WSS Domain (`wss://yare.<domain>/yare-relay`)**:
  - Add Certbot TLS on port 443 in addition to the existing application-layer X25519 + ChaCha20-Poly1305 E2EE (defense-in-depth + hides HTTP metadata on restrictive corporate proxies).
- **Per-Machine / Multi-User Scoped Tokens & Pairing Codes**:
  - Replace single shared `YARE_RELAY_TOKEN` with short-lived pairing codes or per-machine credentials + ACLs so teams or multiple devices can share one relay safely.
- **Persistent Resumable PTY Sessions**:
  - Keep `yare-agent` PTY processes alive across brief Wi-Fi/NAT drops and replay a ring-buffer snapshot when `yare` reconnects automatically.
- **Windows Cloud PC & Linux ARM64 Deep Verification**:
  - CI already builds `yare-agent-windows-x86_64.exe` and `yare-agent-linux-aarch64`. Add dedicated Windows ConPTY smoke tests, Windows service wrapper (`sc.exe` / NSSM), and macOS agent packaging.
- **Agent Background Daemonization (`yare-agent install-service`)**:
  - Add a built-in subcommand to register `yare-agent` as a user-level `systemd --user` service (Linux) or Scheduled Task (Windows) so cloud PCs auto-register on reboot.

## P2 — IDE Intelligence Over `yare-agent` (Zero Local Cache)

- **Remote LSP Proxy -> SweetEditor Native Decorations**:
  - Run `rust-analyzer`, `pyright`, `clangd`, `gopls`, `typescript-language-server` strictly inside `yare-agent` on the remote host (all caches/indexes stay on remote disk).
  - Stream Diagnostics (wavy underlines), Inlay Hints, CodeLens, Go-to-Definition, and Completion items straight into SweetEditor's built-in decoration/completion APIs.
- **Real-Time Remote File Watching (`notify` / `inotify`)**:
  - Push directory change events from `yare-agent` so the Remote Explorer and open tabs detect external changes (e.g. `git checkout`, build generators) automatically.
- **Remote Project-Wide Search (`ripgrep` core)**:
  - Add a `SearchWorkspace` RPC in `yare-protocol` backed by `ignore` + `grep-searcher` inside `yare-agent` for sub-100ms whole-repo search without transferring files locally.

## P3 — Editor UX & Windows Polish

- **Split Editor Panes & Diff View**:
  - Wire SweetEditor's built-in inline Diff API (`editor_set_batch_diff_line_spans`) to remote `git diff`.
- **Windows Credential Manager (`keyring`)**:
  - Optional OS-encrypted vault storage for SSH passphrases and relay tokens instead of memory-only or plaintext `config.toml`.
- **DirectWrite / ClearType Polish & Custom Keymaps**:
  - Expose configurable themes (Light/Dark), custom keymap presets (VS Code / JetBrains / Vim), and font-ligature options.
- **Automatic Self-Updater**:
  - Check GitHub Releases (`WantYoy/yare`) and offer 1-click update for both Windows `yare` and remote `yare-agent`.
