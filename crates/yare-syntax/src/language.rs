#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LanguageId {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
    C,
    Cpp,
    Go,
    Json,
    Bash,
    Toml,
    Markdown,
}

impl LanguageId {
    pub fn from_path(path: &str) -> Option<Self> {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let lower_name = name.to_ascii_lowercase();
        if matches!(
            lower_name.as_str(),
            "cargo.lock" | "cargo.toml" | "pyproject.toml"
        ) {
            return Some(Self::Toml);
        }
        if matches!(lower_name.as_str(), ".bashrc" | ".zshrc" | ".profile") {
            return Some(Self::Bash);
        }

        let ext = lower_name.rsplit_once('.')?.1;
        match ext {
            "rs" => Some(Self::Rust),
            "py" | "pyi" | "pyw" => Some(Self::Python),
            "js" | "mjs" | "cjs" | "jsx" => Some(Self::JavaScript),
            "ts" | "mts" | "cts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            "c" | "h" => Some(Self::C),
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => Some(Self::Cpp),
            "go" => Some(Self::Go),
            "json" | "jsonc" => Some(Self::Json),
            "sh" | "bash" | "zsh" => Some(Self::Bash),
            "toml" => Some(Self::Toml),
            "md" | "markdown" | "mdx" | "mkd" => Some(Self::Markdown),
            _ => None,
        }
    }

    /// Resolves a Markdown fenced code block info tag (e.g. `rust`, `py`, `sh`, `golang`)
    /// into a built-in language for embedded syntax highlighting.
    pub fn from_fence_tag(tag: &str) -> Option<Self> {
        let token = tag
            .trim()
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '{' | ':'))
            .next()?
            .to_ascii_lowercase();
        match token.as_str() {
            "rs" | "rust" => Some(Self::Rust),
            "py" | "python" | "python3" => Some(Self::Python),
            "js" | "javascript" | "jsx" | "mjs" | "cjs" => Some(Self::JavaScript),
            "ts" | "typescript" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            "c" => Some(Self::C),
            "cpp" | "c++" | "cc" | "cxx" | "hpp" => Some(Self::Cpp),
            "go" | "golang" => Some(Self::Go),
            "json" | "jsonc" => Some(Self::Json),
            "sh" | "bash" | "zsh" | "shell" | "console" => Some(Self::Bash),
            "toml" => Some(Self::Toml),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Python => "Python",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Tsx => "TSX",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Go => "Go",
            Self::Json => "JSON",
            Self::Bash => "Shell",
            Self::Toml => "TOML",
            Self::Markdown => "Markdown",
        }
    }
}
