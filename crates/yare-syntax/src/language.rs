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
        }
    }
}
