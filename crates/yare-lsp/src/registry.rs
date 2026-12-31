use std::collections::BTreeMap;
use std::sync::Arc;

use yare_remote::RemoteBackend;
use yare_syntax::LanguageId;

/// Logical LSP server group (e.g. JS/TS/TSX share one TypeScript server, C/C++ share `clangd`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LspLanguageGroup {
    Rust,
    Python,
    TypeScriptJs,
    CCpp,
    Go,
    Shell,
    Json,
    Toml,
}

impl LspLanguageGroup {
    pub fn from_language(lang: LanguageId) -> Self {
        match lang {
            LanguageId::Rust => Self::Rust,
            LanguageId::Python => Self::Python,
            LanguageId::JavaScript | LanguageId::TypeScript | LanguageId::Tsx => Self::TypeScriptJs,
            LanguageId::C | LanguageId::Cpp => Self::CCpp,
            LanguageId::Go => Self::Go,
            LanguageId::Bash => Self::Shell,
            LanguageId::Json => Self::Json,
            LanguageId::Toml => Self::Toml,
        }
    }

    /// Config key inside `[lsp_servers]` of `config.toml`.
    pub fn config_key(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::TypeScriptJs => "typescript",
            Self::CCpp => "cpp",
            Self::Go => "go",
            Self::Shell => "bash",
            Self::Json => "json",
            Self::Toml => "toml",
        }
    }

    /// Default ordered candidate commands to probe automatically.
    pub fn default_candidates(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &["rust-analyzer"],
            Self::Python => &[
                "basedpyright-langserver --stdio",
                "pyright-langserver --stdio",
                "pylsp",
                "jedi-language-server",
                "ruff server",
            ],
            Self::TypeScriptJs => &["typescript-language-server --stdio", "vtsls --stdio"],
            Self::CCpp => &["clangd"],
            Self::Go => &["gopls"],
            Self::Shell => &["bash-language-server start"],
            Self::Json => &["vscode-json-language-server --stdio"],
            Self::Toml => &["taplo lsp stdio"],
        }
    }

    pub fn install_hint(self) -> &'static str {
        match self {
            Self::Rust => "rustup component add rust-analyzer",
            Self::Python => "pip install basedpyright (or pyright / python-lsp-server / ruff)",
            Self::TypeScriptJs => "npm i -g typescript typescript-language-server",
            Self::CCpp => "apt install clangd (or brew/choco install llvm)",
            Self::Go => "go install golang.org/x/tools/gopls@latest",
            Self::Shell => "npm i -g bash-language-server",
            Self::Json => "npm i -g vscode-langservers-extracted",
            Self::Toml => "cargo install taplo-cli --features lsp",
        }
    }
}

/// Maps `yare_syntax::LanguageId` to the standard LSP `textDocument.languageId` string.
pub fn lsp_language_id(lang: LanguageId) -> &'static str {
    match lang {
        LanguageId::Rust => "rust",
        LanguageId::Python => "python",
        LanguageId::JavaScript => "javascript",
        LanguageId::TypeScript => "typescript",
        LanguageId::Tsx => "typescriptreact",
        LanguageId::C => "c",
        LanguageId::Cpp => "cpp",
        LanguageId::Go => "go",
        LanguageId::Json => "json",
        LanguageId::Bash => "shellscript",
        LanguageId::Toml => "toml",
    }
}

fn command_binary(cmd: &str) -> &str {
    cmd.split_whitespace().next().unwrap_or(cmd)
}

/// Resolves an installed local LSP command (checking `overrides` first, then default candidates).
pub async fn resolve_local_server(
    group: LspLanguageGroup,
    overrides: &BTreeMap<String, String>,
) -> Option<String> {
    if let Some(custom) = overrides.get(group.config_key())
        && !custom.trim().is_empty()
    {
        return Some(custom.trim().to_string());
    }
    for &candidate in group.default_candidates() {
        let bin = command_binary(candidate);
        if is_local_binary_available(bin).await {
            return Some(candidate.to_string());
        }
    }
    None
}

/// Resolves an installed remote LSP command on the connected remote host.
pub async fn resolve_remote_server(
    backend: &Arc<dyn RemoteBackend>,
    group: LspLanguageGroup,
    overrides: &BTreeMap<String, String>,
    remote_root: Option<&str>,
) -> Option<String> {
    if let Some(custom) = overrides.get(group.config_key())
        && !custom.trim().is_empty()
    {
        return Some(custom.trim().to_string());
    }
    let remote_is_windows = remote_root.is_some_and(|p| {
        (p.len() >= 2 && p.as_bytes()[1] == b':') || p.contains('\\')
    });
    for &candidate in group.default_candidates() {
        let bin = command_binary(candidate);
        let probe = if remote_is_windows {
            format!("where {bin}")
        } else {
            format!("command -v {bin}")
        };
        if let Ok(out) = backend.exec_command(&probe, None).await
            && out.exit_status == Some(0)
        {
            return Some(candidate.to_string());
        }
    }
    None
}

async fn is_local_binary_available(bin: &str) -> bool {
    #[cfg(windows)]
    let status = {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = tokio::process::Command::new("where");
        cmd.arg(bin)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        cmd.status().await
    };

    #[cfg(not(windows))]
    let status = {
        let mut cmd = tokio::process::Command::new("/bin/sh");
        cmd.arg("-lc")
            .arg(format!("command -v {bin} >/dev/null 2>&1"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        cmd.status().await
    };

    status.map(|s| s.success()).unwrap_or(false)
}
