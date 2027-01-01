use crate::{PluginLanguage, PluginLspConfig, PluginManifest};

/// Curated opt-in plugin catalog exposed in the Extensions sidebar.
///
/// Nothing in this catalog is auto-installed or auto-probed by `yare` core; each entry is
/// written to `<plugins_dir>/<id>/plugin.toml` only when the user explicitly clicks Install.
pub fn official_catalog() -> Vec<PluginManifest> {
    vec![
        rust_analyzer_manifest(),
        clangd_manifest(),
        gopls_manifest(),
        python_basedpyright_manifest(),
        markdown_marksman_manifest(),
        typescript_manifest(),
    ]
}

pub fn rust_analyzer_manifest() -> PluginManifest {
    let mut init = toml::map::Map::new();
    init.insert("checkOnSave".to_string(), toml::Value::Boolean(true));

    PluginManifest {
        id: "rust-analyzer".to_string(),
        name: "Rust (rust-analyzer)".to_string(),
        version: "0.1.0".to_string(),
        description: "Rust completion, diagnostics, hover, goto-definition, formatting, semantic tokens, and code folding via rust-analyzer.".to_string(),
        author: "yare-catalog".to_string(),
        languages: vec![PluginLanguage {
            id: "rust".to_string(),
            extensions: vec!["rs".to_string()],
            filenames: Vec::new(),
        }],
        lsp: Some(PluginLspConfig {
            command: "rust-analyzer".to_string(),
            args: Vec::new(),
            fallback_commands: Vec::new(),
            initialization_options: Some(toml::Value::Table(init)),
            trigger_characters: vec![".".to_string(), ":".to_string()],
            install_command: Some("rustup component add rust-analyzer".to_string()),
            install_hint: Some("Requires rustup (`rustup component add rust-analyzer`).".to_string()),
        }),
        highlight: None,
    }
}

pub fn clangd_manifest() -> PluginManifest {
    PluginManifest {
        id: "clangd".to_string(),
        name: "C / C++ (clangd)".to_string(),
        version: "0.1.0".to_string(),
        description: "C and C++ completion, clang-tidy diagnostics, hover, goto-definition, formatting, semantic tokens, and folding via clangd.".to_string(),
        author: "yare-catalog".to_string(),
        languages: vec![
            PluginLanguage {
                id: "c".to_string(),
                extensions: vec!["c".to_string(), "h".to_string()],
                filenames: Vec::new(),
            },
            PluginLanguage {
                id: "cpp".to_string(),
                extensions: vec![
                    "cc".to_string(),
                    "cpp".to_string(),
                    "cxx".to_string(),
                    "hpp".to_string(),
                    "hh".to_string(),
                    "hxx".to_string(),
                ],
                filenames: Vec::new(),
            },
        ],
        lsp: Some(PluginLspConfig {
            command: "clangd".to_string(),
            args: vec!["--background-index".to_string(), "--clang-tidy".to_string()],
            fallback_commands: Vec::new(),
            initialization_options: None,
            trigger_characters: vec![".".to_string(), ">".to_string(), ":".to_string()],
            install_command: Some("sudo apt-get update && sudo apt-get install -y clangd".to_string()),
            install_hint: Some("Install clangd via apt/dnf/pacman/brew/winget.".to_string()),
        }),
        highlight: None,
    }
}

pub fn gopls_manifest() -> PluginManifest {
    let mut init = toml::map::Map::new();
    init.insert("semanticTokens".to_string(), toml::Value::Boolean(true));
    init.insert("staticcheck".to_string(), toml::Value::Boolean(true));

    PluginManifest {
        id: "gopls".to_string(),
        name: "Go (gopls)".to_string(),
        version: "0.1.0".to_string(),
        description: "Go completion, staticcheck diagnostics, hover, goto-definition, gofmt, semantic tokens, and Go semantic folding via gopls.".to_string(),
        author: "yare-catalog".to_string(),
        languages: vec![PluginLanguage {
            id: "go".to_string(),
            extensions: vec!["go".to_string()],
            filenames: Vec::new(),
        }],
        lsp: Some(PluginLspConfig {
            command: "gopls".to_string(),
            args: Vec::new(),
            fallback_commands: Vec::new(),
            initialization_options: Some(toml::Value::Table(init)),
            trigger_characters: vec![".".to_string()],
            install_command: Some("go install golang.org/x/tools/gopls@latest".to_string()),
            install_hint: Some("Requires Go toolchain (`go install golang.org/x/tools/gopls@latest`).".to_string()),
        }),
        highlight: None,
    }
}

pub fn python_basedpyright_manifest() -> PluginManifest {
    PluginManifest {
        id: "python-basedpyright".to_string(),
        name: "Python (BasedPyright)".to_string(),
        version: "0.1.0".to_string(),
        description: "Python type checking, completion, hover, goto-definition, and semantic tokens (supports basedpyright, pyright, or pylsp).".to_string(),
        author: "yare-catalog".to_string(),
        languages: vec![PluginLanguage {
            id: "python".to_string(),
            extensions: vec!["py".to_string(), "pyi".to_string(), "pyw".to_string()],
            filenames: Vec::new(),
        }],
        lsp: Some(PluginLspConfig {
            command: "basedpyright-langserver".to_string(),
            args: vec!["--stdio".to_string()],
            fallback_commands: vec![
                "pyright-langserver --stdio".to_string(),
                "pylsp".to_string(),
            ],
            initialization_options: None,
            trigger_characters: vec![".".to_string()],
            install_command: Some(
                "if command -v uv >/dev/null 2>&1; then uv tool install basedpyright; elif command -v pipx >/dev/null 2>&1; then pipx install basedpyright; else pip3 install --user basedpyright; fi".to_string(),
            ),
            install_hint: Some("Install via `uv tool install basedpyright`, `pipx install basedpyright`, or `pip install basedpyright`.".to_string()),
        }),
        highlight: None,
    }
}

pub fn markdown_marksman_manifest() -> PluginManifest {
    PluginManifest {
        id: "markdown-marksman".to_string(),
        name: "Markdown (Marksman)".to_string(),
        version: "0.1.0".to_string(),
        description: "Markdown heading & wiki-link completion, cross-doc go-to-definition, broken-link diagnostics, hover, and section folding via Marksman.".to_string(),
        author: "yare-catalog".to_string(),
        languages: vec![PluginLanguage {
            id: "markdown".to_string(),
            extensions: vec![
                "md".to_string(),
                "markdown".to_string(),
                "mdx".to_string(),
                "mkd".to_string(),
            ],
            filenames: Vec::new(),
        }],
        lsp: Some(PluginLspConfig {
            command: "marksman".to_string(),
            args: vec!["server".to_string()],
            fallback_commands: Vec::new(),
            initialization_options: None,
            trigger_characters: vec!["[".to_string(), "#".to_string(), "/".to_string()],
            install_command: Some(
                "mkdir -p \"$HOME/.local/bin\" && ARCH=$(uname -m) && case \"$ARCH\" in x86_64) BIN=marksman-linux-x64;; aarch64|arm64) BIN=marksman-linux-arm64;; *) echo \"Unsupported arch: $ARCH\"; exit 1;; esac && curl -fsSL \"https://github.com/artempyanykh/marksman/releases/latest/download/$BIN\" -o \"$HOME/.local/bin/marksman\" && chmod +x \"$HOME/.local/bin/marksman\" && \"$HOME/.local/bin/marksman\" --version".to_string(),
            ),
            install_hint: Some("Downloads official Marksman binary to `~/.local/bin/marksman` (or `brew install marksman`).".to_string()),
        }),
        highlight: None,
    }
}

pub fn typescript_manifest() -> PluginManifest {
    PluginManifest {
        id: "typescript".to_string(),
        name: "TypeScript & JavaScript".to_string(),
        version: "0.1.0".to_string(),
        description: "TS/JS/TSX/JSX completion, type diagnostics, hover, goto-definition, formatting, and semantic tokens via typescript-language-server.".to_string(),
        author: "yare-catalog".to_string(),
        languages: vec![
            PluginLanguage {
                id: "typescript".to_string(),
                extensions: vec!["ts".to_string(), "mts".to_string(), "cts".to_string()],
                filenames: Vec::new(),
            },
            PluginLanguage {
                id: "typescriptreact".to_string(),
                extensions: vec!["tsx".to_string()],
                filenames: Vec::new(),
            },
            PluginLanguage {
                id: "javascript".to_string(),
                extensions: vec!["js".to_string(), "mjs".to_string(), "cjs".to_string()],
                filenames: Vec::new(),
            },
            PluginLanguage {
                id: "javascriptreact".to_string(),
                extensions: vec!["jsx".to_string()],
                filenames: Vec::new(),
            },
        ],
        lsp: Some(PluginLspConfig {
            command: "typescript-language-server".to_string(),
            args: vec!["--stdio".to_string()],
            fallback_commands: Vec::new(),
            initialization_options: None,
            trigger_characters: vec![".".to_string()],
            install_command: Some("npm install -g typescript typescript-language-server".to_string()),
            install_hint: Some("Requires Node.js (`npm install -g typescript typescript-language-server`).".to_string()),
        }),
        highlight: None,
    }
}
