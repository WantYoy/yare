# yare Plugins

`yare` core does **not** hardcode or auto-probe language servers. Language intelligence (LSP) is provided exclusively by plugins installed by the user.

## Plugin Directories

- **Windows**: `%APPDATA%\yare\plugins\<plugin-id>\plugin.toml`
- **Linux**: `~/.config/yare/plugins/<plugin-id>/plugin.toml`
- **Per-workspace**: `<workspace>\.yare\plugins\<plugin-id>\plugin.toml`

## Installing an Example Plugin

Copy any folder under `plugins/examples/` into your plugins directory (or add a plugin directly from the **Extensions** panel in the yare sidebar).

```toml
id = "rust-analyzer"
name = "Rust Analyzer"
version = "0.1.0"
description = "Rust language support via rust-analyzer"

[[languages]]
id = "rust"
extensions = ["rs"]

[lsp]
command = "rust-analyzer"
args = []
```
