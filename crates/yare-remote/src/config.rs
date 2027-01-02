use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use ssh2_config::{ParseRule, SshConfig};

/// Persistent authentication configuration.
/// Passwords and private-key passphrases are NEVER persisted to disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuthConfig {
    AskPassword,
    KeyFile { path: String },
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self::KeyFile {
            path: default_identity_file(),
        }
    }
}

/// Runtime-only secret credentials held strictly in RAM for the current session.
#[derive(Debug, Clone, Default)]
pub struct ConnectCredentials {
    pub password: Option<String>,
    pub key_passphrase: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostProfile {
    pub name: String,
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub default_dir: String,
    #[serde(default)]
    pub auth: AuthConfig,
    /// Ephemeral flag marking profiles imported read-only from `~/.ssh/config`.
    #[serde(skip)]
    pub from_ssh_config: bool,
}

impl Default for HostProfile {
    fn default() -> Self {
        Self {
            name: String::new(),
            host: String::new(),
            port: default_ssh_port(),
            username: default_username(),
            default_dir: String::new(),
            auth: AuthConfig::default(),
            from_ssh_config: false,
        }
    }
}

impl HostProfile {
    pub fn display_label(&self) -> String {
        if !self.name.trim().is_empty() {
            self.name.clone()
        } else if self.port == 22 {
            format!("{}@{}", self.username, self.host)
        } else {
            format!("{}@{}:{}", self.username, self.host, self.port)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorPreferences {
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_tab_size")]
    pub tab_size: u8,
    #[serde(default = "default_true")]
    pub insert_spaces: bool,
    #[serde(default)]
    pub wrap_lines: bool,
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            font_size: default_font_size(),
            tab_size: default_tab_size(),
            insert_spaces: true,
            wrap_lines: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickRunPreset {
    pub name: String,
    pub command: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayPreferences {
    #[serde(default)]
    pub relay_url: String,
    #[serde(default)]
    pub remember_token: bool,
    #[serde(default)]
    pub saved_token: Option<String>,
    #[serde(default)]
    pub last_machine_id: String,
}

/// Minimal local configuration stored at `%APPDATA%\yare\config.toml` (Windows)
/// or `~/.config/yare/config.toml` (Linux).
/// Never stores source files, build caches, or SSH passwords.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YareConfig {
    #[serde(default)]
    pub hosts: Vec<HostProfile>,
    #[serde(default)]
    pub relay: RelayPreferences,
    #[serde(default)]
    pub editor: EditorPreferences,
    #[serde(default = "default_quick_run_presets")]
    pub quick_run: Vec<QuickRunPreset>,
    /// Plugin IDs explicitly disabled by the user.
    #[serde(default)]
    pub disabled_plugins: Vec<String>,
    /// Active external VS Code `.vsix` color theme ID (`None` = minimal neutral default).
    #[serde(default)]
    pub active_theme: Option<String>,
    /// OpenVSX-compatible extension registry API endpoint for searching/downloading `.vsix` packages.
    #[serde(default = "default_openvsx_url")]
    pub openvsx_url: String,
    /// Explicit per-extension / per-filename highlighter choices (`"ext:rs" -> "<plugin>::<engine>::<syntax>"`
    /// or `"__none__"` when disabled) whenever multiple highlight plugins match the same file.
    #[serde(default)]
    pub preferred_grammars: HashMap<String, String>,
    /// Recently opened local workspace folders (paths only, max 8; never caches source files).
    #[serde(default)]
    pub recent_workspaces: Vec<String>,
}

impl YareConfig {
    /// Records `path` as the most recently opened local workspace folder (deduped, capped at 8).
    pub fn record_recent_workspace(&mut self, path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recent_workspaces
            .retain(|existing| existing != trimmed);
        self.recent_workspaces.insert(0, trimmed.to_string());
        self.recent_workspaces.truncate(8);
    }
}

impl Default for YareConfig {
    fn default() -> Self {
        Self {
            hosts: Vec::new(),
            relay: RelayPreferences::default(),
            editor: EditorPreferences::default(),
            quick_run: default_quick_run_presets(),
            disabled_plugins: Vec::new(),
            active_theme: None,
            openvsx_url: default_openvsx_url(),
            preferred_grammars: HashMap::new(),
            recent_workspaces: Vec::new(),
        }
    }
}

fn default_openvsx_url() -> String {
    "https://open-vsx.org/api".to_string()
}

fn default_ssh_port() -> u16 {
    22
}

fn default_font_size() -> f32 {
    14.5
}

fn default_tab_size() -> u8 {
    4
}

fn default_true() -> bool {
    true
}

fn default_username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "root".to_string())
}

fn default_identity_file() -> String {
    if let Some(home) = dirs::home_dir() {
        for candidate in ["id_ed25519", "id_rsa", "id_ecdsa"] {
            let p = home.join(".ssh").join(candidate);
            if p.exists() {
                return p.to_string_lossy().into_owned();
            }
        }
        return home
            .join(".ssh")
            .join("id_ed25519")
            .to_string_lossy()
            .into_owned();
    }
    "~/.ssh/id_ed25519".to_string()
}

fn default_quick_run_presets() -> Vec<QuickRunPreset> {
    vec![
        QuickRunPreset {
            name: "Cargo Run".to_string(),
            command: "cargo run".to_string(),
        },
        QuickRunPreset {
            name: "Cargo Test".to_string(),
            command: "cargo test".to_string(),
        },
        QuickRunPreset {
            name: "Python Current File".to_string(),
            command: "python3 \"{file}\"".to_string(),
        },
        QuickRunPreset {
            name: "Node Current File".to_string(),
            command: "node \"{file}\"".to_string(),
        },
        QuickRunPreset {
            name: "Go Run Dir".to_string(),
            command: "go run \"{dir}\"".to_string(),
        },
        QuickRunPreset {
            name: "Make".to_string(),
            command: "make".to_string(),
        },
    ]
}

/// Returns `%APPDATA%\yare\config.toml` on Windows and `~/.config/yare/config.toml` on Linux.
pub fn config_path() -> Result<PathBuf> {
    let base = dirs::config_dir().context("unable to resolve platform config directory")?;
    Ok(base.join("yare").join("config.toml"))
}

pub fn load_config() -> YareConfig {
    let Ok(path) = config_path() else {
        return YareConfig::default();
    };
    load_config_from(&path).unwrap_or_default()
}

pub fn load_config_from(path: &Path) -> Result<YareConfig> {
    if !path.exists() {
        return Ok(YareConfig::default());
    }
    let content = fs::read_to_string(path)
        .with_context(|| format!("failed to read config at {}", path.display()))?;
    let parsed: YareConfig = toml::from_str(&content)
        .with_context(|| format!("failed to parse TOML config at {}", path.display()))?;
    Ok(parsed)
}

pub fn save_config(cfg: &YareConfig) -> Result<()> {
    let path = config_path()?;
    save_config_to(&path, cfg)
}

pub fn save_config_to(path: &Path, cfg: &YareConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create config dir {}", parent.display()))?;
    }
    let mut sanitized = cfg.clone();
    sanitized.hosts.retain(|h| !h.from_ssh_config);
    if !sanitized.relay.remember_token {
        sanitized.relay.saved_token = None;
    }
    let rendered = toml::to_string_pretty(&sanitized).context("failed to serialize config TOML")?;
    fs::write(path, rendered)
        .with_context(|| format!("failed to write config at {}", path.display()))?;
    Ok(())
}

/// Expand leading `~/` to the local user's home directory (used for SSH private key paths).
pub fn expand_local_tilde(raw: &str) -> PathBuf {
    if let Some(stripped) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"))
        && let Some(home) = dirs::home_dir()
    {
        return home.join(stripped);
    }
    PathBuf::from(raw)
}

/// Read-only import of concrete host entries from `~/.ssh/config`.
pub fn load_ssh_config_hosts() -> Vec<HostProfile> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let path = home.join(".ssh").join("config");
    let Ok(file) = File::open(&path) else {
        return Vec::new();
    };
    let mut reader = BufReader::new(file);
    parse_ssh_config_hosts(&mut reader)
}

pub fn parse_ssh_config_hosts(reader: &mut impl BufRead) -> Vec<HostProfile> {
    let Ok(ssh_cfg) = SshConfig::default().parse(reader, ParseRule::ALLOW_UNKNOWN_FIELDS) else {
        return Vec::new();
    };

    let mut seen = std::collections::HashSet::new();
    let mut profiles = Vec::new();
    let fallback_user = default_username();

    for host_block in ssh_cfg.get_hosts() {
        if host_block.criteria.is_some() {
            continue;
        }
        for clause in &host_block.pattern {
            if clause.negated
                || clause.pattern.contains('*')
                || clause.pattern.contains('?')
                || clause.pattern.trim().is_empty()
            {
                continue;
            }
            let alias = clause.pattern.clone();
            if !seen.insert(alias.clone()) {
                continue;
            }
            let params = ssh_cfg.query(&alias);
            let hostname = params.host_name.unwrap_or_else(|| alias.clone());
            let port = params.port.unwrap_or(22);
            let username = params.user.unwrap_or_else(|| fallback_user.clone());
            let auth = match params
                .identity_file
                .and_then(|mut files| files.drain(..).next())
            {
                Some(key_path) => AuthConfig::KeyFile {
                    path: key_path.to_string_lossy().into_owned(),
                },
                None => AuthConfig::default(),
            };
            profiles.push(HostProfile {
                name: alias,
                host: hostname,
                port,
                username,
                default_dir: String::new(),
                auth,
                from_ssh_config: true,
            });
        }
    }

    profiles
}
