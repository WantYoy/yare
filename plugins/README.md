# yare Extensions & Plugins

`yare` enforces a strict **zero-built-in kernel**: no concrete themes, code snippets, language grammars, or language servers are hardcoded inside the binary. All language & appearance capabilities are loaded dynamically from external **`.yare`** native packages or **VS Code `.vsix`** packages.

## 1. Dual Highlight Engines (`SweetLine` + `TextMate`)

`yare` ships both engines in the kernel (with **0** built-in grammars):

- **SweetLine** (C++17 incremental lexer + Dyck scope indent guides + native UTF-16 output) — first-class engine for yare's own `.yare` plugin ecosystem.
- **TextMate** (pure-Rust `syntect` with `.tmLanguage.json` / `.tmLanguage` XML plist / `.sublime-syntax` loader) — zero-porting compatibility with the VS Code `.vsix` & OpenVSX ecosystem.
- **Unified Theme Bridging**: Any installed `.vsix` or `.yare` color theme dynamically styles **both** TextMate scopes, SweetLine semantic style names, and LSP `semanticTokens`.

## 2. Multi-Highlighter Conflict Selection

Whenever **2 or more** enabled plugins match the same file (whether two VS Code `.vsix` extensions for the same language, two `.yare` plugins, or a SweetLine + TextMate mix):

- An inline selector bar appears above the editor so you explicitly pick which highlight plugin to enable for that file type (or **Plain Text** to disable).
- Your selection is persisted in `config.toml` (`preferred_grammars`) and can be switched at any time from the **Status Bar** highlighter menu.

## 3. Native `.yare` Extension Package Format

A `.yare` package is a standard ZIP archive containing `plugin.toml` at the root (or inside a single top-level directory) along with any external grammar, theme, snippet, or language-configuration files:

```toml
id = "yare.my-lang"
name = "MyLang (SweetLine)"
version = "0.1.0"
description = "SweetLine syntax highlighting + LSP for MyLang"

[[languages]]
id = "mylang"
aliases = ["MyLang"]
extensions = ["ml"]
configuration = "./language-configuration.json"

[[grammars]]
engine = "sweetline"             # "sweetline" | "textmate"
language = "mylang"
path = "./syntaxes/mylang.json"  # SweetLine JSON syntax rule
inline_style = false             # false = follow active color theme; true = use inline styles[]
macros = []                      # optional SweetLine #ifdef macros

[[themes]]
label = "My Custom Dark"
ui_theme = "vs-dark"
path = "./themes/dark.json"

[[snippets]]
language = "mylang"
path = "./snippets/mylang.json"

[lsp]
command = "mylang-lsp"
args = ["--stdio"]
trigger_characters = ["."]
```

Import `.yare` or `.vsix` packages by:
- Clicking **`Import`** in the Extensions sidebar (`Ctrl+Shift+X`), **or**
- **Dragging & dropping** a `.yare` / `.vsix` file onto the `yare` window, **or**
- Passing it on the CLI: `yare my-extension.yare`, **or**
- Installing VS Code `.vsix` extensions directly from the **OpenVSX** tab in the Extensions sidebar.

## 4. Plugin Directories

- **Windows**: `%APPDATA%\yare\plugins\<plugin-id>\`
- **Linux**: `~/.config/yare/plugins/<plugin-id>/`
- **Per-workspace**: `<workspace>\.yare\plugins\<plugin-id>\`

Editing and saving any `plugin.toml`, `package.json`, or `yare-lsp.toml` inside `yare` hot-reloads extensions automatically.
