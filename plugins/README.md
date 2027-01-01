# yare Extensions & Plugins

`yare` enforces a strict **zero-built-in kernel**: no concrete themes, code snippets, language grammars, or language servers are hardcoded inside the binary. All language & appearance capabilities are loaded dynamically from external VS Code `.vsix` packages or external manifests.

## 1. Install Directly from OpenVSX Store

Open the **Extensions** panel (`Ctrl+Shift+X`) inside `yare` and switch to the **OpenVSX** tab:

- Search any VS Code color theme (dark or light), language grammar (including obscure/cold languages), or snippet pack from [OpenVSX](https://open-vsx.org/) (or configure a custom mirror in **Settings → OpenVSX API**).
- Click **Install** to download, unpack, and hot-load the `.vsix` immediately — no restart required.

## 2. Import Local `.vsix` Packages (Zero-Porting)

You can import any standard VS Code `.vsix` archive directly:

- Click **`.vsix`** in the Extensions sidebar header (`Ctrl+Shift+X`), **or**
- **Drag & drop** a `.vsix` file straight onto the `yare` window, **or**
- Pass a `.vsix` path on the command line: `yare my-extension.vsix`.

`yare` dynamically reads standard VS Code `extension/package.json` + `package.nls.json` contributions:

| VS Code `contributes` Field | Dynamic Runtime Support in `yare` |
| :--- | :--- |
| `themes` (JSONC + `include` inheritance) | Full workbench UI theme (dark & light) + editor `tokenColors` + LSP semantic token styling |
| `grammars` (`.tmLanguage.json`, `.tmLanguage` XML plist, `.sublime-syntax`) | Dynamic TextMate lexical syntax highlighting (UTF-16 accurate for CJK & emoji) |
| `languages` + `language-configuration.json` | File extension / filename language detection, bracket matching & auto-closing pairs |
| `snippets` (JSONC) | Merged into the `Ctrl+Space` completion popup (works with or without LSP) |
| Optional `yare-lsp.toml` / `contributes.yareLsp` | Attaches any Local or Remote stdio LSP server (completions, diagnostics, hover, goto-definition, formatting, semantic tokens, code folding) |

## 3. Attach an External LSP Server

- **On any installed `.vsix` language extension**: click **`LSP Cmd`** on its card in the Extensions panel to save a companion `<extension-dir>/yare-lsp.toml`.
- **Standalone external `plugin.toml`**: click **`+`** in the Extensions panel, or copy any external example from `plugins/examples/` into your plugins directory:
  - **Windows**: `%APPDATA%\yare\plugins\<plugin-id>\`
  - **Linux**: `~/.config/yare/plugins/<plugin-id>/`
  - **Per-workspace**: `<workspace>\.yare\plugins\<plugin-id>\`

Editing and saving any `plugin.toml`, `package.json`, or `yare-lsp.toml` inside `yare` hot-reloads extensions automatically.
