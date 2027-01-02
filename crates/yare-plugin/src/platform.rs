use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::PluginLspConfig;

/// Operating system family of a local or remote execution target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostOs {
    Linux,
    Windows,
    MacOs,
    Other,
}

impl HostOs {
    pub fn current() -> Self {
        match std::env::consts::OS {
            "linux" => Self::Linux,
            "windows" => Self::Windows,
            "macos" => Self::MacOs,
            _ => Self::Other,
        }
    }

    pub fn parse_loose(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.contains("linux") {
            Self::Linux
        } else if lower.contains("win") || lower.contains("mingw") || lower.contains("msys") {
            Self::Windows
        } else if lower.contains("darwin") || lower.contains("mac") {
            Self::MacOs
        } else {
            Self::Other
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Windows => "windows",
            Self::MacOs => "macos",
            Self::Other => "other",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::Windows => "Windows",
            Self::MacOs => "macOS",
            Self::Other => "Unknown OS",
        }
    }

    pub fn is_unix_like(self) -> bool {
        matches!(self, Self::Linux | Self::MacOs)
    }
}

/// CPU architecture of a local or remote execution target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostArch {
    #[serde(alias = "amd64", alias = "x64")]
    X86_64,
    #[serde(alias = "arm64")]
    Aarch64,
    Other,
}

impl HostArch {
    pub fn current() -> Self {
        Self::parse_loose(std::env::consts::ARCH)
    }

    pub fn parse_loose(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "x86_64" | "amd64" | "x64" => Self::X86_64,
            "aarch64" | "arm64" => Self::Aarch64,
            _ => Self::Other,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
            Self::Other => "other",
        }
    }
}

/// Preferred binary source when launching an LSP server on the target host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LspBinarySource {
    /// Use yare's isolated per-plugin sandbox if installed; otherwise transparently reuse the
    /// user's existing system binary (e.g. from apt/rustup/go).
    #[default]
    Auto,
    /// Always use the user's system `PATH` binary (ignores yare sandbox).
    System,
    /// Always use yare's isolated per-plugin sandbox (ignores system `PATH`).
    Sandbox,
}

impl LspBinarySource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (Sandbox -> System)",
            Self::System => "System PATH only",
            Self::Sandbox => "yare Sandbox only",
        }
    }
}

/// Which concrete source is currently active after probing both System & Sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedBinarySource {
    System,
    Sandbox,
}

impl ResolvedBinarySource {
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Sandbox => "yare Sandbox",
        }
    }
}

/// Whether an install method stays completely isolated inside yare's per-plugin sandbox or modifies
/// system/user global directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallScope {
    #[default]
    Sandbox,
    System,
}

/// Result of probing BOTH the user's system `PATH` and yare's isolated per-plugin sandbox.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DualBinaryProbeResult {
    pub system_path: Option<String>,
    pub system_version: Option<String>,
    pub sandbox_path: Option<String>,
    pub sandbox_version: Option<String>,
}

impl DualBinaryProbeResult {
    pub fn active_source(&self, pref: LspBinarySource) -> Option<ResolvedBinarySource> {
        match pref {
            LspBinarySource::Auto => {
                if self.sandbox_path.is_some() {
                    Some(ResolvedBinarySource::Sandbox)
                } else if self.system_path.is_some() {
                    Some(ResolvedBinarySource::System)
                } else {
                    None
                }
            }
            LspBinarySource::System => self
                .system_path
                .as_ref()
                .map(|_| ResolvedBinarySource::System),
            LspBinarySource::Sandbox => self
                .sandbox_path
                .as_ref()
                .map(|_| ResolvedBinarySource::Sandbox),
        }
    }

    pub fn active_version(&self, pref: LspBinarySource) -> Option<&str> {
        match self.active_source(pref)? {
            ResolvedBinarySource::Sandbox => self.sandbox_version.as_deref(),
            ResolvedBinarySource::System => self.system_version.as_deref(),
        }
    }
}

/// Probed capabilities and paths of either the local machine or the connected remote host.
///
/// All OS-specific shell quoting, sandbox layout, PATH assembly, and installer script synthesis
/// are isolated inside this module so core plugin/LSP code remains platform-neutral.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetEnvironment {
    pub os: HostOs,
    pub arch: HostArch,
    /// Linux distribution identifier from `/etc/os-release` (e.g. `"ubuntu"`, `"fedora"`, `"arch"`).
    pub distro: Option<String>,
    pub is_root: bool,
    pub has_sudo: bool,
    pub home_dir: Option<String>,
    /// Isolated per-plugin LSP sandbox root on the target host
    /// (e.g. `~/.local/share/yare/lsp` on Unix or `%LOCALAPPDATA%\yare\lsp` on Windows).
    pub lsp_sandbox_root: Option<String>,
    /// CLI package managers, toolchains, and archive utilities detected on the target host.
    pub available_tools: BTreeSet<String>,
    /// `true` once a live probe has completed; `false` when using an initial pre-probe hint.
    pub probed: bool,
}

const KNOWN_PROBE_TOOLS: &[&str] = &[
    "rustup", "cargo", "go", "npm", "pnpm", "yarn", "uv", "pipx", "pip3", "pip", "python3",
    "python", "apt-get", "dnf", "pacman", "apk", "zypper", "brew", "winget", "scoop", "choco",
    "curl", "wget", "tar", "unzip", "gzip", "xz", "sudo",
];

impl TargetEnvironment {
    /// Probes the current local machine synchronously without spawning any shell subprocess.
    pub fn local_current() -> Self {
        let os = HostOs::current();
        let arch = HostArch::current();
        let home = dirs::home_dir();
        let home_dir = home.as_ref().map(|p| p.to_string_lossy().into_owned());
        let lsp_sandbox_root = local_lsp_sandbox_root(os, home.as_deref());
        let distro = if os == HostOs::Linux {
            detect_local_linux_distro()
        } else {
            None
        };

        let mut search_dirs: Vec<PathBuf> = Vec::new();
        if let Some(ref h) = home {
            if os.is_unix_like() {
                search_dirs.push(h.join(".cargo").join("bin"));
                search_dirs.push(h.join("go").join("bin"));
                search_dirs.push(h.join(".local").join("bin"));
            } else if os == HostOs::Windows {
                search_dirs.push(h.join(".cargo").join("bin"));
                search_dirs.push(h.join("go").join("bin"));
                search_dirs.push(h.join("scoop").join("shims"));
            }
        }
        if let Some(path_os) = std::env::var_os("PATH") {
            search_dirs.extend(std::env::split_paths(&path_os));
        }

        let mut available_tools = BTreeSet::new();
        for &tool in KNOWN_PROBE_TOOLS {
            if find_executable_in_dirs(tool, &search_dirs, os).is_some() {
                available_tools.insert(tool.to_string());
            }
        }

        let has_sudo = os.is_unix_like() && available_tools.contains("sudo");
        let is_root = local_is_root();

        Self {
            os,
            arch,
            distro,
            is_root,
            has_sudo,
            home_dir,
            lsp_sandbox_root,
            available_tools,
            probed: true,
        }
    }

    /// Creates a pre-probe fallback environment for a remote host (before `remote_probe_command` completes).
    pub fn default_remote(os_hint: Option<&str>, arch_hint: Option<&str>) -> Self {
        let os = os_hint
            .map(HostOs::parse_loose)
            .filter(|&o| o != HostOs::Other)
            .unwrap_or(HostOs::Linux);
        let arch = arch_hint
            .map(HostArch::parse_loose)
            .filter(|&a| a != HostArch::Other)
            .unwrap_or(HostArch::X86_64);
        Self {
            os,
            arch,
            distro: None,
            is_root: false,
            has_sudo: false,
            home_dir: None,
            lsp_sandbox_root: None,
            available_tools: BTreeSet::new(),
            probed: false,
        }
    }

    /// Platform asset key used to index `[lsp.install.assets]` (e.g. `"linux-x86_64"`, `"windows-x86_64"`).
    pub fn platform_key(&self) -> String {
        format!("{}-{}", self.os.as_str(), self.arch.as_str())
    }

    pub fn has_tool(&self, name: &str) -> bool {
        self.available_tools.contains(name)
    }

    /// Returns the isolated sandbox directory path for `plugin_id` on this target host.
    pub fn sandbox_dir_for(&self, plugin_id: &str) -> Option<String> {
        let safe_id = sanitize_plugin_id(plugin_id)?;
        if self.os == HostOs::Windows {
            let root = self
                .lsp_sandbox_root
                .as_deref()
                .unwrap_or("%LOCALAPPDATA%\\yare\\lsp")
                .trim_end_matches(['\\', '/']);
            Some(format!("{root}\\{safe_id}"))
        } else {
            let root = self
                .lsp_sandbox_root
                .as_deref()
                .unwrap_or("$HOME/.local/share/yare/lsp")
                .trim_end_matches('/');
            Some(format!("{root}/{safe_id}"))
        }
    }

    /// Returns the isolated sandbox `bin/` directory for `plugin_id` on this target host.
    pub fn sandbox_bin_dir_for(&self, plugin_id: &str) -> Option<String> {
        let dir = self.sandbox_dir_for(plugin_id)?;
        if self.os == HostOs::Windows {
            Some(format!("{dir}\\bin"))
        } else {
            Some(format!("{dir}/bin"))
        }
    }

    pub fn summary_label(&self) -> String {
        let mut head = format!("{} {}", self.os.display_name(), self.arch.as_str());
        if let Some(d) = self.distro.as_deref().filter(|s| !s.is_empty()) {
            head.push_str(&format!(" ({d})"));
        }
        if !self.probed {
            head.push_str(" · probing...");
            return head;
        }
        let managers: Vec<&str> = self
            .available_tools
            .iter()
            .map(String::as_str)
            .filter(|t| {
                matches!(
                    *t,
                    "rustup"
                        | "cargo"
                        | "go"
                        | "npm"
                        | "pnpm"
                        | "uv"
                        | "python3"
                        | "python"
                        | "apt-get"
                        | "dnf"
                        | "pacman"
                        | "apk"
                        | "zypper"
                        | "brew"
                        | "winget"
                        | "scoop"
                        | "choco"
                        | "curl"
                )
            })
            .collect();
        if managers.is_empty() {
            head
        } else {
            format!("{head} · tools: {}", managers.join(", "))
        }
    }
}

/// System/global package managers for optional `kind = "package"` fallback methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageManager {
    Rustup,
    Cargo,
    Go,
    Npm,
    Pnpm,
    Yarn,
    Uv,
    Pipx,
    Pip,
    Apt,
    Dnf,
    Pacman,
    Apk,
    Zypper,
    Brew,
    Winget,
    Scoop,
    Choco,
}

impl PackageManager {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rustup => "rustup",
            Self::Cargo => "cargo",
            Self::Go => "go",
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Uv => "uv",
            Self::Pipx => "pipx",
            Self::Pip => "pip",
            Self::Apt => "apt",
            Self::Dnf => "dnf",
            Self::Pacman => "pacman",
            Self::Apk => "apk",
            Self::Zypper => "zypper",
            Self::Brew => "brew",
            Self::Winget => "winget",
            Self::Scoop => "scoop",
            Self::Choco => "choco",
        }
    }

    pub fn required_tools(self) -> &'static [&'static str] {
        match self {
            Self::Rustup => &["rustup"],
            Self::Cargo => &["cargo"],
            Self::Go => &["go"],
            Self::Npm => &["npm"],
            Self::Pnpm => &["pnpm"],
            Self::Yarn => &["yarn"],
            Self::Uv => &["uv"],
            Self::Pipx => &["pipx"],
            Self::Pip => &["pip3", "pip"],
            Self::Apt => &["apt-get"],
            Self::Dnf => &["dnf"],
            Self::Pacman => &["pacman"],
            Self::Apk => &["apk"],
            Self::Zypper => &["zypper"],
            Self::Brew => &["brew"],
            Self::Winget => &["winget"],
            Self::Scoop => &["scoop"],
            Self::Choco => &["choco"],
        }
    }

    pub fn supported_os(self, os: HostOs) -> bool {
        match self {
            Self::Apt | Self::Dnf | Self::Pacman | Self::Apk | Self::Zypper => os == HostOs::Linux,
            Self::Brew => matches!(os, HostOs::Linux | HostOs::MacOs),
            Self::Winget | Self::Scoop | Self::Choco => os == HostOs::Windows,
            Self::Rustup
            | Self::Cargo
            | Self::Go
            | Self::Npm
            | Self::Pnpm
            | Self::Yarn
            | Self::Uv
            | Self::Pipx
            | Self::Pip => true,
        }
    }

    pub fn needs_root_on_unix(self) -> bool {
        matches!(
            self,
            Self::Apt | Self::Dnf | Self::Pacman | Self::Apk | Self::Zypper
        )
    }
}

/// Archive format for `[[lsp.install]]` (`kind = "github_release"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveFormat {
    #[default]
    Raw,
    Gz,
    Zip,
    TarGz,
    TarXz,
}

/// Per-platform release asset descriptor inside `[lsp.install.assets]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ReleaseAsset {
    /// Exact asset filename on GitHub Releases (e.g. `"marksman-linux-x64"`).
    #[serde(default)]
    pub file: Option<String>,
    /// Regex matched against release asset `browser_download_url` via the GitHub Releases API
    /// when filenames embed version numbers (e.g. `"clangd-linux-[0-9.]+\\.zip"`).
    #[serde(default)]
    pub asset_pattern: Option<String>,
    /// Archive packaging format (`"raw"` | `"gz"` | `"zip"` | `"tar_gz"` | `"tar_xz"`).
    #[serde(default)]
    pub archive: ArchiveFormat,
    /// Optional relative path or filename inside the extracted archive (defaults to `binary`).
    #[serde(default)]
    pub bin_path: Option<String>,
}

/// Declarative, zero-pollution-first LSP installation strategy in `plugin.toml` (`[[lsp.install]]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LspInstallMethod {
    /// Download and atomically unpack a prebuilt GitHub Release into `<sandbox>/current/`
    /// (preserving sibling runtime resources such as clangd headers), exposing `<sandbox>/bin/<binary>`.
    GithubRelease {
        repo: String,
        #[serde(default)]
        tag: Option<String>,
        binary: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        assets: BTreeMap<String, ReleaseAsset>,
    },
    /// Install Python LSP into an isolated `<sandbox>/venv` via `uv` or `python -m venv`
    /// (zero pollution of `~/.local/bin` or global site-packages).
    PythonVenv {
        #[serde(default)]
        package: Option<String>,
        #[serde(default)]
        packages: Vec<String>,
        binary: String,
        #[serde(default)]
        label: Option<String>,
    },
    /// Install Node LSP locally into `<sandbox>/npm/node_modules` via `npm --prefix`
    /// (zero `-g` global pollution).
    NpmLocal {
        packages: Vec<String>,
        binary: String,
        /// Optional package name used for upstream npm version checks (defaults to last entry in `packages`).
        #[serde(default)]
        version_package: Option<String>,
        #[serde(default)]
        label: Option<String>,
    },
    /// Install Go LSP via `GOBIN=<sandbox>/bin go install <module>@<ver|latest>`
    /// (zero pollution of `~/go/bin`).
    GoSandbox {
        module: String,
        binary: String,
        #[serde(default)]
        label: Option<String>,
    },
    /// Install Rust crate via `cargo install --root <sandbox> --force <package>`
    /// (zero pollution of `~/.cargo/bin`).
    CargoSandbox {
        package: String,
        binary: String,
        #[serde(default)]
        label: Option<String>,
    },
    /// Optional system/global package manager install (explicitly marked `System-wide` in UI).
    Package {
        manager: PackageManager,
        #[serde(default)]
        package: Option<String>,
        #[serde(default)]
        packages: Vec<String>,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        os: Vec<HostOs>,
        #[serde(default)]
        interactive: Option<bool>,
    },
    /// Custom command gated by target OS, architecture, and required tools.
    Command {
        #[serde(default)]
        label: Option<String>,
        command: String,
        #[serde(default)]
        os: Vec<HostOs>,
        #[serde(default)]
        arch: Vec<HostArch>,
        #[serde(default)]
        requires: Vec<String>,
        #[serde(default)]
        interactive: bool,
        #[serde(default = "default_system_scope")]
        scope: InstallScope,
    },
}

fn default_system_scope() -> InstallScope {
    InstallScope::System
}

/// Optional per-OS command/args/env override under `[lsp.platform.<os>]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PlatformLspOverride {
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Option<Vec<String>>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// Concrete installation plan produced by evaluating `[[lsp.install]]` against a `TargetEnvironment`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedInstallPlan {
    pub label: String,
    pub badge: String,
    pub scope: InstallScope,
    pub command: String,
    pub available: bool,
    pub recommended: bool,
    /// When `true` (e.g. requires `sudo`), prefer running in the interactive terminal PTY.
    pub interactive: bool,
    pub reason: Option<String>,
}

/// Returns the single-shot probe command to run on a remote host via `RemoteBackend::exec_command`.
pub fn remote_probe_command(os_hint: Option<HostOs>) -> &'static str {
    match os_hint {
        Some(HostOs::Windows) => windows_adapter::REMOTE_PROBE_CMD,
        _ => unix_adapter::REMOTE_PROBE_CMD,
    }
}

/// Parses stdout from `remote_probe_command` into a populated `TargetEnvironment`.
pub fn parse_remote_probe_output(stdout: &str) -> TargetEnvironment {
    let mut os = HostOs::Linux;
    let mut arch = HostArch::X86_64;
    let mut distro = None;
    let mut is_root = false;
    let mut home_dir = None;
    let mut lsp_sandbox_root = None;
    let mut available_tools = BTreeSet::new();

    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "YARE_OS" => {
                let parsed = HostOs::parse_loose(v);
                if parsed != HostOs::Other {
                    os = parsed;
                }
            }
            "YARE_ARCH" => {
                let parsed = HostArch::parse_loose(v);
                if parsed != HostArch::Other {
                    arch = parsed;
                }
            }
            "YARE_DISTRO" if !v.is_empty() => {
                distro = Some(v.trim_matches('"').to_ascii_lowercase());
            }
            "YARE_UID" => {
                is_root = v == "0";
            }
            "YARE_IS_ADMIN" => {
                is_root = v.eq_ignore_ascii_case("true") || v == "1";
            }
            "YARE_HOME" if !v.is_empty() => {
                home_dir = Some(v.to_string());
            }
            "YARE_LSP_ROOT" if !v.is_empty() => {
                lsp_sandbox_root = Some(v.to_string());
            }
            "YARE_TOOLS" => {
                for tok in v.split_whitespace() {
                    if !tok.is_empty() {
                        available_tools.insert(tok.to_string());
                    }
                }
            }
            _ => {}
        }
    }

    if lsp_sandbox_root.is_none()
        && let Some(ref home) = home_dir
    {
        lsp_sandbox_root = Some(default_lsp_sandbox_root_for(os, home));
    }
    let has_sudo = os.is_unix_like() && available_tools.contains("sudo");

    TargetEnvironment {
        os,
        arch,
        distro,
        is_root,
        has_sudo,
        home_dir,
        lsp_sandbox_root,
        available_tools,
        probed: true,
    }
}

/// Builds a platform-adapted command line to launch the LSP server over stdio on `env`,
/// respecting `lsp.binary_source` (`Auto` / `System` / `Sandbox`).
pub fn build_launch_command(
    plugin_id: &str,
    lsp: &PluginLspConfig,
    env: &TargetEnvironment,
) -> String {
    let (primary_cmd, primary_args, merged_env) = resolve_effective_command(lsp, env.os);
    let primary_full = format_cmd_and_args(&primary_cmd, &primary_args);
    let mut candidates = Vec::with_capacity(1 + lsp.fallback_commands.len());
    candidates.push(primary_full);
    for fb in &lsp.fallback_commands {
        let trimmed = fb.trim();
        if !trimmed.is_empty() {
            candidates.push(trimmed.to_string());
        }
    }
    let sandbox_bin = env.sandbox_bin_dir_for(plugin_id);

    if env.os == HostOs::Windows {
        windows_adapter::build_launch_command(
            &candidates,
            &merged_env,
            &lsp.extra_paths,
            sandbox_bin.as_deref(),
            lsp.binary_source,
        )
    } else {
        unix_adapter::build_launch_command(
            &candidates,
            &merged_env,
            &lsp.extra_paths,
            sandbox_bin.as_deref(),
            lsp.binary_source,
        )
    }
}

/// Builds a fast command that probes BOTH the user's system `PATH` and yare's isolated per-plugin
/// sandbox, returning resolved paths and `--version` output for each source.
pub fn build_dual_binary_probe_command(
    plugin_id: &str,
    lsp: &PluginLspConfig,
    env: &TargetEnvironment,
) -> String {
    let (primary_cmd, _, _) = resolve_effective_command(lsp, env.os);
    let mut bins = Vec::with_capacity(1 + lsp.fallback_commands.len());
    if let Some(b) = first_command_token(&primary_cmd) {
        bins.push(b.to_string());
    }
    for fb in &lsp.fallback_commands {
        if let Some(b) = first_command_token(fb)
            && !bins.iter().any(|existing| existing == b)
        {
            bins.push(b.to_string());
        }
    }
    let version_args: Vec<String> = if lsp.version_args.is_empty() {
        vec!["--version".to_string()]
    } else {
        lsp.version_args.clone()
    };
    let sandbox_bin = env.sandbox_bin_dir_for(plugin_id);

    if env.os == HostOs::Windows {
        windows_adapter::build_dual_binary_probe_command(
            &bins,
            &version_args,
            &lsp.extra_paths,
            sandbox_bin.as_deref(),
        )
    } else {
        unix_adapter::build_dual_binary_probe_command(
            &bins,
            &version_args,
            &lsp.extra_paths,
            sandbox_bin.as_deref(),
        )
    }
}

/// Parses stdout from `build_dual_binary_probe_command`.
pub fn parse_dual_binary_probe_output(stdout: &str) -> DualBinaryProbeResult {
    let mut res = DualBinaryProbeResult::default();
    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        match k.trim() {
            "YARE_SYS_PATH" => res.system_path = Some(v.to_string()),
            "YARE_SYS_VER" => res.system_version = Some(v.to_string()),
            "YARE_SBX_PATH" => res.sandbox_path = Some(v.to_string()),
            "YARE_SBX_VER" => res.sandbox_version = Some(v.to_string()),
            _ => {}
        }
    }
    res
}

/// Builds a command that cleanly removes ONLY yare's isolated sandbox for `plugin_id`
/// (zero impact on system binaries or user directories).
pub fn build_sandbox_uninstall_command(
    plugin_id: &str,
    env: &TargetEnvironment,
) -> Option<String> {
    let sandbox_dir = env.sandbox_dir_for(plugin_id)?;
    if env.os == HostOs::Windows {
        Some(windows_adapter::build_sandbox_uninstall_command(&sandbox_dir))
    } else {
        Some(unix_adapter::build_sandbox_uninstall_command(&sandbox_dir))
    }
}

/// Evaluates every `[[lsp.install]]` strategy declared by `lsp` against `env`.
/// Prioritizes zero-pollution `Sandbox` methods when picking `recommended = true`.
pub fn resolve_install_plans(
    plugin_id: &str,
    lsp: &PluginLspConfig,
    env: &TargetEnvironment,
) -> Vec<ResolvedInstallPlan> {
    let target_ver = lsp
        .target_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("latest"));
    let sandbox_dir = env.sandbox_dir_for(plugin_id);

    let mut plans = Vec::with_capacity(lsp.install.len());
    for method in &lsp.install {
        plans.push(resolve_single_install_method(
            method,
            sandbox_dir.as_deref(),
            target_ver,
            env,
        ));
    }

    // Prefer the first available zero-pollution Sandbox method as `recommended`; fall back to
    // the first available System method only when no Sandbox method is available.
    if let Some(first_sbx) = plans
        .iter_mut()
        .find(|p| p.available && p.scope == InstallScope::Sandbox)
    {
        first_sbx.recommended = true;
    } else if let Some(first_any) = plans.iter_mut().find(|p| p.available) {
        first_any.recommended = true;
    }
    plans
}

fn resolve_single_install_method(
    method: &LspInstallMethod,
    sandbox_dir: Option<&str>,
    target_version: Option<&str>,
    env: &TargetEnvironment,
) -> ResolvedInstallPlan {
    let ver_suffix = target_version
        .map(|v| format!(" [{v}]"))
        .unwrap_or_else(|| " [latest]".to_string());

    match method {
        LspInstallMethod::GithubRelease {
            repo,
            tag,
            binary,
            label,
            assets,
        } => {
            let effective_tag = target_version.or(tag.as_deref());
            let display_label = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|l| format!("{l}{ver_suffix}"))
                .unwrap_or_else(|| format!("Sandbox GitHub Release `{binary}` ({repo}){ver_suffix}"));
            let pkey = env.platform_key();
            let Some(asset) = assets.get(&pkey) else {
                return unavailable_plan(
                    display_label,
                    "Sandbox · GitHub",
                    InstallScope::Sandbox,
                    format!("No prebuilt asset declared for `{pkey}`"),
                );
            };
            let Some(sbx) = sandbox_dir else {
                return unavailable_plan(
                    display_label,
                    "Sandbox · GitHub",
                    InstallScope::Sandbox,
                    "Invalid plugin ID for sandbox directory".to_string(),
                );
            };

            let (command, missing_tool) = if env.os == HostOs::Windows {
                windows_adapter::build_github_release_sandbox_install(
                    repo,
                    effective_tag,
                    binary,
                    asset,
                    sbx,
                )
            } else {
                unix_adapter::build_github_release_sandbox_install(
                    repo,
                    effective_tag,
                    binary,
                    asset,
                    sbx,
                    env,
                )
            };

            ResolvedInstallPlan {
                label: display_label,
                badge: "Sandbox · GitHub".to_string(),
                scope: InstallScope::Sandbox,
                available: !command.is_empty() && missing_tool.is_none(),
                command,
                recommended: false,
                interactive: false,
                reason: missing_tool,
            }
        }
        LspInstallMethod::PythonVenv {
            package,
            packages,
            binary,
            label,
        } => {
            let pkgs = collect_pkgs(package, packages);
            let display_label = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|l| format!("{l}{ver_suffix}"))
                .unwrap_or_else(|| format!("Isolated Python venv ({}){ver_suffix}", pkgs.join(", ")));
            if pkgs.is_empty() {
                return unavailable_plan(
                    display_label,
                    "Sandbox · venv",
                    InstallScope::Sandbox,
                    "No Python package declared".to_string(),
                );
            }
            let Some(sbx) = sandbox_dir else {
                return unavailable_plan(
                    display_label,
                    "Sandbox · venv",
                    InstallScope::Sandbox,
                    "Invalid plugin ID for sandbox directory".to_string(),
                );
            };

            let has_uv = env.has_tool("uv");
            let has_py = !env.probed || env.has_tool("python3") || env.has_tool("python");
            if !has_uv && !has_py {
                return unavailable_plan(
                    display_label,
                    "Sandbox · venv",
                    InstallScope::Sandbox,
                    "Requires `uv` or `python3`/`python` on target host".to_string(),
                );
            }

            let versioned_pkgs: Vec<String> = pkgs
                .iter()
                .enumerate()
                .map(|(idx, p)| {
                    if idx == 0
                        && let Some(ver) = target_version
                    {
                        format!("{p}=={ver}")
                    } else {
                        p.clone()
                    }
                })
                .collect();

            let command = if env.os == HostOs::Windows {
                windows_adapter::build_python_venv_sandbox_install(
                    &versioned_pkgs,
                    binary,
                    sbx,
                    has_uv,
                )
            } else {
                unix_adapter::build_python_venv_sandbox_install(
                    &versioned_pkgs,
                    binary,
                    sbx,
                    has_uv,
                    env,
                )
            };

            ResolvedInstallPlan {
                label: display_label,
                badge: if has_uv {
                    "Sandbox · uv venv".to_string()
                } else {
                    "Sandbox · venv".to_string()
                },
                scope: InstallScope::Sandbox,
                command,
                available: true,
                recommended: false,
                interactive: false,
                reason: None,
            }
        }
        LspInstallMethod::NpmLocal {
            packages,
            binary,
            version_package,
            label,
        } => {
            let pkgs: Vec<String> = packages
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let display_label = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|l| format!("{l}{ver_suffix}"))
                .unwrap_or_else(|| format!("Isolated npm sandbox ({}){ver_suffix}", pkgs.join(", ")));
            if pkgs.is_empty() {
                return unavailable_plan(
                    display_label,
                    "Sandbox · npm",
                    InstallScope::Sandbox,
                    "No npm packages declared".to_string(),
                );
            }
            let Some(sbx) = sandbox_dir else {
                return unavailable_plan(
                    display_label,
                    "Sandbox · npm",
                    InstallScope::Sandbox,
                    "Invalid plugin ID for sandbox directory".to_string(),
                );
            };
            if env.probed && !env.has_tool("npm") {
                return unavailable_plan(
                    display_label,
                    "Sandbox · npm",
                    InstallScope::Sandbox,
                    "Requires `npm` on target host".to_string(),
                );
            }

            let target_pkg = version_package
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| pkgs.last().map(String::as_str));
            let spec_pkgs: Vec<String> = pkgs
                .iter()
                .map(|p| {
                    if target_pkg == Some(p.as_str()) {
                        let ver = target_version.unwrap_or("latest");
                        format!("{p}@{ver}")
                    } else {
                        format!("{p}@latest")
                    }
                })
                .collect();

            let command = if env.os == HostOs::Windows {
                windows_adapter::build_npm_sandbox_install(&spec_pkgs, binary, sbx)
            } else {
                unix_adapter::build_npm_sandbox_install(&spec_pkgs, binary, sbx)
            };

            ResolvedInstallPlan {
                label: display_label,
                badge: "Sandbox · npm".to_string(),
                scope: InstallScope::Sandbox,
                command,
                available: true,
                recommended: false,
                interactive: false,
                reason: None,
            }
        }
        LspInstallMethod::GoSandbox {
            module,
            binary,
            label,
        } => {
            let mod_clean = module
                .trim()
                .split('@')
                .next()
                .unwrap_or("")
                .trim();
            let ver = target_version.unwrap_or("latest");
            let spec = format!("{mod_clean}@{ver}");
            let display_label = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|l| format!("{l}{ver_suffix}"))
                .unwrap_or_else(|| format!("Isolated Go sandbox ({spec})"));
            if mod_clean.is_empty() {
                return unavailable_plan(
                    display_label,
                    "Sandbox · go",
                    InstallScope::Sandbox,
                    "No Go module declared".to_string(),
                );
            }
            let Some(sbx) = sandbox_dir else {
                return unavailable_plan(
                    display_label,
                    "Sandbox · go",
                    InstallScope::Sandbox,
                    "Invalid plugin ID for sandbox directory".to_string(),
                );
            };
            if env.probed && !env.has_tool("go") {
                return unavailable_plan(
                    display_label,
                    "Sandbox · go",
                    InstallScope::Sandbox,
                    "Requires `go` toolchain on target host".to_string(),
                );
            }

            let command = if env.os == HostOs::Windows {
                windows_adapter::build_go_sandbox_install(&spec, binary, sbx)
            } else {
                unix_adapter::build_go_sandbox_install(&spec, binary, sbx)
            };

            ResolvedInstallPlan {
                label: display_label,
                badge: "Sandbox · go".to_string(),
                scope: InstallScope::Sandbox,
                command,
                available: true,
                recommended: false,
                interactive: false,
                reason: None,
            }
        }
        LspInstallMethod::CargoSandbox {
            package,
            binary,
            label,
        } => {
            let pkg = package.trim();
            let display_label = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|l| format!("{l}{ver_suffix}"))
                .unwrap_or_else(|| format!("Isolated Cargo sandbox ({pkg}){ver_suffix}"));
            if pkg.is_empty() {
                return unavailable_plan(
                    display_label,
                    "Sandbox · cargo",
                    InstallScope::Sandbox,
                    "No Cargo crate declared".to_string(),
                );
            }
            let Some(sbx) = sandbox_dir else {
                return unavailable_plan(
                    display_label,
                    "Sandbox · cargo",
                    InstallScope::Sandbox,
                    "Invalid plugin ID for sandbox directory".to_string(),
                );
            };
            if env.probed && !env.has_tool("cargo") {
                return unavailable_plan(
                    display_label,
                    "Sandbox · cargo",
                    InstallScope::Sandbox,
                    "Requires `cargo` on target host".to_string(),
                );
            }

            let command = if env.os == HostOs::Windows {
                windows_adapter::build_cargo_sandbox_install(pkg, target_version, binary, sbx)
            } else {
                unix_adapter::build_cargo_sandbox_install(pkg, target_version, binary, sbx)
            };

            ResolvedInstallPlan {
                label: display_label,
                badge: "Sandbox · cargo".to_string(),
                scope: InstallScope::Sandbox,
                command,
                available: true,
                recommended: false,
                interactive: false,
                reason: None,
            }
        }
        LspInstallMethod::Package {
            manager,
            package,
            packages,
            label,
            os,
            interactive,
        } => {
            let pkgs = collect_pkgs(package, packages);
            let default_label = format!("System/Global {} ({})", manager.label(), pkgs.join(", "));
            let display_label = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or(default_label);

            let os_ok = manager.supported_os(env.os) && (os.is_empty() || os.contains(&env.os));
            if !os_ok {
                return unavailable_plan(
                    display_label,
                    manager.label(),
                    InstallScope::System,
                    format!("Not applicable on {}", env.os.display_name()),
                );
            }
            if pkgs.is_empty() {
                return unavailable_plan(
                    display_label,
                    manager.label(),
                    InstallScope::System,
                    "No package name declared in plugin.toml".to_string(),
                );
            }

            let req = manager.required_tools();
            let tool_present = !env.probed || req.iter().any(|t| env.has_tool(t));
            let need_sudo = env.os.is_unix_like() && manager.needs_root_on_unix() && !env.is_root;
            let sudo_ok = !need_sudo || !env.probed || env.has_sudo;

            let command = if env.os == HostOs::Windows {
                windows_adapter::build_package_install_command(*manager, &pkgs)
            } else {
                unix_adapter::build_package_install_command(*manager, &pkgs, need_sudo, env)
            };

            let (available, reason) = if !tool_present {
                (
                    false,
                    Some(format!("Requires `{}` on target host", req.join("` or `"))),
                )
            } else if !sudo_ok {
                (
                    false,
                    Some("Requires root or `sudo` on target host".to_string()),
                )
            } else {
                (true, None)
            };

            let is_interactive = interactive.unwrap_or(need_sudo);
            ResolvedInstallPlan {
                label: display_label,
                badge: manager.label().to_string(),
                scope: InstallScope::System,
                command,
                available,
                recommended: false,
                interactive: is_interactive,
                reason,
            }
        }
        LspInstallMethod::Command {
            label,
            command,
            os,
            arch,
            requires,
            interactive,
            scope,
        } => {
            let display_label = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| "Custom install command".to_string());

            let os_ok = os.is_empty() || os.contains(&env.os);
            let arch_ok = arch.is_empty() || arch.contains(&env.arch);
            let missing_req: Vec<&str> = if env.probed {
                requires
                    .iter()
                    .map(String::as_str)
                    .filter(|t| !env.has_tool(t))
                    .collect()
            } else {
                Vec::new()
            };

            let (available, reason) = if !os_ok {
                (
                    false,
                    Some(format!("Not applicable on {}", env.os.display_name())),
                )
            } else if !arch_ok {
                (
                    false,
                    Some(format!("Not applicable on {}", env.arch.as_str())),
                )
            } else if !missing_req.is_empty() {
                (
                    false,
                    Some(format!(
                        "Requires `{}` on target host",
                        missing_req.join("`, `")
                    )),
                )
            } else if command.trim().is_empty() {
                (false, Some("Empty command".to_string()))
            } else {
                (true, None)
            };

            ResolvedInstallPlan {
                label: display_label,
                badge: "Custom".to_string(),
                scope: *scope,
                command: command.trim().to_string(),
                available,
                recommended: false,
                interactive: *interactive,
                reason,
            }
        }
    }
}

fn unavailable_plan(
    label: String,
    badge: &str,
    scope: InstallScope,
    reason: String,
) -> ResolvedInstallPlan {
    ResolvedInstallPlan {
        label,
        badge: badge.to_string(),
        scope,
        command: String::new(),
        available: false,
        recommended: false,
        interactive: false,
        reason: Some(reason),
    }
}

fn collect_pkgs(package: &Option<String>, packages: &[String]) -> Vec<String> {
    let mut pkgs = Vec::new();
    if let Some(p) = package.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        pkgs.push(p.to_string());
    }
    for p in packages {
        let t = p.trim();
        if !t.is_empty() && !pkgs.iter().any(|x| x == t) {
            pkgs.push(t.to_string());
        }
    }
    pkgs
}

fn sanitize_plugin_id(id: &str) -> Option<&str> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        None
    } else {
        Some(trimmed)
    }
}

fn resolve_effective_command(
    lsp: &PluginLspConfig,
    os: HostOs,
) -> (String, Vec<String>, BTreeMap<String, String>) {
    let mut cmd = lsp.command.clone();
    let mut args = lsp.args.clone();
    let mut env_vars = lsp.env.clone();

    if let Some(ov) = lsp.platform.get(os.as_str()) {
        if let Some(c) = ov.command.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            cmd = c.to_string();
        }
        if let Some(a) = &ov.args {
            args = a.clone();
        }
        for (k, v) in &ov.env {
            env_vars.insert(k.clone(), v.clone());
        }
    }
    (cmd, args, env_vars)
}

pub(crate) fn format_cmd_and_args(command: &str, args: &[String]) -> String {
    let base = command.trim();
    if args.is_empty() {
        return base.to_string();
    }
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(base.to_string());
    for arg in args {
        if arg.chars().any(char::is_whitespace) && !arg.starts_with('"') {
            parts.push(format!("\"{}\"", arg.replace('"', "\\\"")));
        } else {
            parts.push(arg.clone());
        }
    }
    parts.join(" ")
}

fn first_command_token(full_cmd: &str) -> Option<&str> {
    let trimmed = full_cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().filter(|s| !s.is_empty())
    } else {
        trimmed.split_whitespace().next()
    }
}

fn default_lsp_sandbox_root_for(os: HostOs, home: &str) -> String {
    let trimmed = home.trim_end_matches(['/', '\\']);
    if os == HostOs::Windows {
        format!("{trimmed}\\AppData\\Local\\yare\\lsp")
    } else {
        format!("{trimmed}/.local/share/yare/lsp")
    }
}

fn local_lsp_sandbox_root(os: HostOs, home: Option<&std::path::Path>) -> Option<String> {
    if os == HostOs::Windows {
        dirs::data_local_dir()
            .map(|d| d.join("yare").join("lsp"))
            .or_else(|| home.map(|h| h.join("AppData").join("Local").join("yare").join("lsp")))
            .map(|p| p.to_string_lossy().into_owned())
    } else {
        dirs::data_local_dir()
            .map(|d| d.join("yare").join("lsp"))
            .or_else(|| {
                home.map(|h| h.join(".local").join("share").join("yare").join("lsp"))
            })
            .map(|p| p.to_string_lossy().into_owned())
    }
}

fn find_executable_in_dirs(tool: &str, dirs: &[PathBuf], os: HostOs) -> Option<PathBuf> {
    for dir in dirs {
        if os == HostOs::Windows {
            for ext in ["", ".exe", ".cmd", ".bat"] {
                let cand = dir.join(format!("{tool}{ext}"));
                if cand.is_file() {
                    return Some(cand);
                }
            }
        } else {
            let cand = dir.join(tool);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn detect_local_linux_distro() -> Option<String> {
    let raw = std::fs::read_to_string("/etc/os-release").ok()?;
    for line in raw.lines() {
        if let Some(id) = line.strip_prefix("ID=") {
            let clean = id.trim().trim_matches('"').to_ascii_lowercase();
            if !clean.is_empty() {
                return Some(clean);
            }
        }
    }
    None
}

fn local_is_root() -> bool {
    #[cfg(unix)]
    {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("Uid:"))
                    .and_then(|l| l.split_whitespace().nth(2))
                    .map(|euid| euid == "0")
            })
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        false
    }
}

// =============================================================================
// Unix (Linux / macOS) Platform Adapter
// =============================================================================
mod unix_adapter {
    use std::collections::BTreeMap;

    use super::{
        ArchiveFormat, LspBinarySource, PackageManager, ReleaseAsset, TargetEnvironment,
        first_command_token,
    };

    pub const REMOTE_PROBE_CMD: &str = concat!(
        "PATH=\"$HOME/.cargo/bin:$HOME/go/bin:$HOME/.local/bin:/usr/local/go/bin:/opt/homebrew/bin:/usr/local/bin:$PATH\"; ",
        "LSP_ROOT=\"${XDG_DATA_HOME:-$HOME/.local/share}/yare/lsp\"; ",
        "echo \"YARE_OS=$(uname -s 2>/dev/null || echo linux)\"; ",
        "echo \"YARE_ARCH=$(uname -m 2>/dev/null || echo x86_64)\"; ",
        "echo \"YARE_UID=$(id -u 2>/dev/null || echo 1000)\"; ",
        "echo \"YARE_HOME=$HOME\"; ",
        "echo \"YARE_LSP_ROOT=$LSP_ROOT\"; ",
        "if [ -r /etc/os-release ]; then . /etc/os-release 2>/dev/null; echo \"YARE_DISTRO=$ID\"; fi; ",
        "TOOLS=\"\"; ",
        "for t in rustup cargo go npm pnpm yarn uv pipx pip3 pip python3 python apt-get dnf pacman apk zypper brew curl wget tar unzip gzip xz sudo; do ",
        "if command -v \"$t\" >/dev/null 2>&1; then TOOLS=\"$TOOLS $t\"; fi; ",
        "done; ",
        "echo \"YARE_TOOLS=$TOOLS\""
    );

    pub fn sh_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "'\\''"))
    }

    /// Quotes a path while allowing `$HOME` expansion when the path is a pre-probe template.
    fn sh_path(s: &str) -> String {
        if s.contains("$HOME") {
            format!("\"{}\"", s.replace('"', "\\\""))
        } else {
            sh_quote(s)
        }
    }

    fn system_path_prefix(extra_paths: &[String]) -> String {
        let mut dirs: Vec<String> = Vec::new();
        for p in extra_paths {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                dirs.push(trimmed.to_string());
            }
        }
        dirs.extend([
            "$HOME/.cargo/bin".to_string(),
            "$HOME/go/bin".to_string(),
            "$HOME/.local/bin".to_string(),
            "/usr/local/go/bin".to_string(),
            "/opt/homebrew/bin".to_string(),
        ]);
        format!("export PATH=\"{}:$PATH\"", dirs.join(":"))
    }

    pub fn build_launch_command(
        candidates: &[String],
        env_vars: &BTreeMap<String, String>,
        extra_paths: &[String],
        sandbox_bin: Option<&str>,
        source: LspBinarySource,
    ) -> String {
        let mut env_exports = String::new();
        for (k, v) in env_vars {
            if !k.trim().is_empty() {
                env_exports.push_str(&format!("export {}={}; ", k.trim(), sh_quote(v)));
            }
        }

        let sys_path = system_path_prefix(extra_paths);

        if source == LspBinarySource::Sandbox {
            let sbx = sandbox_bin.unwrap_or("$HOME/.local/share/yare/lsp/unknown/bin");
            let sbx_q = sh_path(sbx);
            let mut script = format!("{sys_path}; {env_exports}SBX={sbx_q}; ");
            let mut tried = Vec::new();
            for (idx, full) in candidates.iter().enumerate() {
                let Some(bin) = first_command_token(full) else {
                    continue;
                };
                tried.push(bin);
                let rest_args = full[bin.len()..].trim();
                let kw = if idx == 0 { "if" } else { "elif" };
                let exec_line = if rest_args.is_empty() {
                    format!("exec \"$SBX/{bin}\"")
                } else {
                    format!("exec \"$SBX/{bin}\" {rest_args}")
                };
                script.push_str(&format!("{kw} [ -x \"$SBX/{bin}\" ]; then {exec_line}; "));
            }
            let missing = tried.join(", ");
            script.push_str(&format!(
                "else echo \"LSP not installed in yare sandbox (expected: {missing} in $SBX)\" >&2; exit 127; fi"
            ));
            return script;
        }

        // In Auto mode put sandbox bin FIRST so user-installed sandbox overrides system PATH,
        // while seamlessly reusing system binaries when sandbox is not installed.
        let prefix = if source == LspBinarySource::Auto
            && let Some(sbx) = sandbox_bin
        {
            format!(
                "{sys_path}; export PATH={}:\"$PATH\"; {env_exports}",
                sh_path(sbx)
            )
        } else {
            format!("{sys_path}; {env_exports}")
        };

        if candidates.len() <= 1 {
            let single = candidates.first().map(String::as_str).unwrap_or("");
            return format!("{prefix}exec {single}");
        }

        let mut script = prefix;
        let mut bins_tried = Vec::new();
        for (idx, full) in candidates.iter().enumerate() {
            let Some(bin) = first_command_token(full) else {
                continue;
            };
            bins_tried.push(bin);
            let kw = if idx == 0 { "if" } else { "elif" };
            script.push_str(&format!(
                "{kw} command -v {} >/dev/null 2>&1; then exec {full}; ",
                sh_quote(bin)
            ));
        }
        let missing = bins_tried.join(", ");
        script.push_str(&format!(
            "else echo \"LSP binary not found in PATH (tried: {missing})\" >&2; exit 127; fi"
        ));
        script
    }

    pub fn build_dual_binary_probe_command(
        bins: &[String],
        version_args: &[String],
        extra_paths: &[String],
        sandbox_bin: Option<&str>,
    ) -> String {
        if bins.is_empty() {
            return "true".to_string();
        }
        let sys_path = system_path_prefix(extra_paths);
        let ver_flags: String = version_args
            .iter()
            .map(|a| sh_quote(a))
            .collect::<Vec<_>>()
            .join(" ");
        let bin_list: String = bins
            .iter()
            .map(|b| sh_quote(b))
            .collect::<Vec<_>>()
            .join(" ");
        let sbx_expr = sandbox_bin
            .map(sh_path)
            .unwrap_or_else(|| "''".to_string());

        format!(
            "{sys_path}; \
SYS_BIN=\"\"; for b in {bin_list}; do p=$(command -v \"$b\" 2>/dev/null || true); if [ -n \"$p\" ]; then SYS_BIN=\"$p\"; break; fi; done; \
if [ -n \"$SYS_BIN\" ]; then echo \"YARE_SYS_PATH=$SYS_BIN\"; V=$(\"$SYS_BIN\" {ver_flags} 2>&1 | head -n 1 | tr -d '\\r'); echo \"YARE_SYS_VER=$V\"; fi; \
SBX={sbx_expr}; SBX_BIN=\"\"; \
if [ -n \"$SBX\" ] && [ -d \"$SBX\" ]; then for b in {bin_list}; do if [ -x \"$SBX/$b\" ]; then SBX_BIN=\"$SBX/$b\"; break; fi; done; fi; \
if [ -n \"$SBX_BIN\" ]; then echo \"YARE_SBX_PATH=$SBX_BIN\"; V=$(\"$SBX_BIN\" {ver_flags} 2>&1 | head -n 1 | tr -d '\\r'); echo \"YARE_SBX_VER=$V\"; fi"
        )
    }

    pub fn build_sandbox_uninstall_command(sandbox_dir: &str) -> String {
        format!("rm -rf {}", sh_path(sandbox_dir))
    }

    pub fn build_github_release_sandbox_install(
        repo: &str,
        tag: Option<&str>,
        binary: &str,
        asset: &ReleaseAsset,
        sandbox_dir: &str,
        env: &TargetEnvironment,
    ) -> (String, Option<String>) {
        let has_curl = !env.probed || env.has_tool("curl");
        let has_wget = env.has_tool("wget");
        if !has_curl && !has_wget {
            return (
                String::new(),
                Some("Requires `curl` or `wget` on target host".to_string()),
            );
        }

        match asset.archive {
            ArchiveFormat::Gz if env.probed && !env.has_tool("gzip") => {
                return (String::new(), Some("Requires `gzip` on target host".to_string()));
            }
            ArchiveFormat::Zip
                if env.probed && !env.has_tool("unzip") && !env.has_tool("python3") =>
            {
                return (
                    String::new(),
                    Some("Requires `unzip` or `python3` on target host".to_string()),
                );
            }
            ArchiveFormat::TarGz | ArchiveFormat::TarXz if env.probed && !env.has_tool("tar") => {
                return (String::new(), Some("Requires `tar` on target host".to_string()));
            }
            _ => {}
        }

        let url_setup = if let Some(file) = asset.file.as_deref().filter(|s| !s.is_empty()) {
            let url = match tag.map(str::trim).filter(|t| !t.is_empty() && *t != "latest") {
                Some(t) => format!("https://github.com/{repo}/releases/download/{t}/{file}"),
                None => format!("https://github.com/{repo}/releases/latest/download/{file}"),
            };
            format!("URL={}", sh_quote(&url))
        } else if let Some(pat) = asset.asset_pattern.as_deref().filter(|s| !s.is_empty()) {
            let api_url = match tag.map(str::trim).filter(|t| !t.is_empty() && *t != "latest") {
                Some(t) => format!("https://api.github.com/repos/{repo}/releases/tags/{t}"),
                None => format!("https://api.github.com/repos/{repo}/releases/latest"),
            };
            let fetch_api = if has_curl {
                format!("curl -fsSL {}", sh_quote(&api_url))
            } else {
                format!("wget -qO- {}", sh_quote(&api_url))
            };
            format!(
                "URL=$({fetch_api} | grep -oE {} | head -n 1); [ -n \"$URL\" ] || {{ echo \"Matching GitHub asset not found\" >&2; exit 1; }}",
                sh_quote(&format!("https://github\\.com/[^\"]*{pat}"))
            )
        } else {
            return (
                String::new(),
                Some("GitHub release asset missing `file` or `asset_pattern`".to_string()),
            );
        };

        let download_to = |dest: &str| {
            if has_curl {
                format!("curl -fsSL \"$URL\" -o {dest}")
            } else {
                format!("wget -qO {dest} \"$URL\"")
            }
        };

        let bin_in_archive = asset
            .bin_path
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(binary);
        let sbx_q = sh_path(sandbox_dir);
        let bin_q = sh_quote(binary);

        let extract_step = match asset.archive {
            ArchiveFormat::Raw => format!(
                "{dl}; chmod +x \"$STAGE/dist/{binary}\"",
                dl = download_to(&format!("\"$STAGE/dist/{binary}\"")),
            ),
            ArchiveFormat::Gz => format!(
                "{dl}; gzip -dc \"$STAGE/asset.gz\" > \"$STAGE/dist/{binary}\"; chmod +x \"$STAGE/dist/{binary}\"",
                dl = download_to("\"$STAGE/asset.gz\""),
            ),
            ArchiveFormat::Zip => {
                let unpack = if !env.probed || env.has_tool("unzip") {
                    "unzip -qo \"$STAGE/asset.zip\" -d \"$STAGE/dist\"".to_string()
                } else {
                    "python3 -m zipfile -e \"$STAGE/asset.zip\" \"$STAGE/dist\"".to_string()
                };
                format!("{dl}; {unpack}", dl = download_to("\"$STAGE/asset.zip\""))
            }
            ArchiveFormat::TarGz => format!(
                "{dl}; tar -xzf \"$STAGE/asset.tgz\" -C \"$STAGE/dist\"",
                dl = download_to("\"$STAGE/asset.tgz\"")
            ),
            ArchiveFormat::TarXz => format!(
                "{dl}; tar -xJf \"$STAGE/asset.txz\" -C \"$STAGE/dist\"",
                dl = download_to("\"$STAGE/asset.txz\"")
            ),
        };

        // Atomic install: unpack full release tree into staging (preserving sibling lib/headers),
        // locate binary inside dist, swap into `$SBX/current`, and symlink `$SBX/bin/<binary>`.
        let cmd = format!(
            "set -e; SBX={sbx_q}; STAGE=\"$SBX/.staging-$$\"; mkdir -p \"$STAGE/dist\" \"$SBX/bin\"; \
trap 'rm -rf \"$STAGE\"' EXIT; \
{url_setup}; {extract_step}; \
SRC=$(find \"$STAGE/dist\" -type f -path {pat} | head -n 1); \
[ -n \"$SRC\" ] || SRC=$(find \"$STAGE/dist\" -type f -name {bin_q} | head -n 1); \
[ -n \"$SRC\" ] || {{ echo \"Binary not found in archive\" >&2; exit 1; }}; \
chmod +x \"$SRC\"; \
REL=\"${{SRC#$STAGE/dist/}}\"; \
rm -rf \"$SBX/current.old\"; \
if [ -d \"$SBX/current\" ]; then mv \"$SBX/current\" \"$SBX/current.old\"; fi; \
mv \"$STAGE/dist\" \"$SBX/current\"; \
ln -sf \"../current/$REL\" \"$SBX/bin/{binary}\"; \
rm -rf \"$SBX/current.old\"",
            pat = sh_quote(&format!("*{bin_in_archive}")),
        );
        (cmd, None)
    }

    pub fn build_python_venv_sandbox_install(
        pkgs: &[String],
        binary: &str,
        sandbox_dir: &str,
        use_uv: bool,
        env: &TargetEnvironment,
    ) -> String {
        let sbx_q = sh_path(sandbox_dir);
        let quoted_pkgs = pkgs.iter().map(|p| sh_quote(p)).collect::<Vec<_>>().join(" ");
        let sys_path = system_path_prefix(&[]);
        let py = if !env.probed || env.has_tool("python3") {
            "python3"
        } else {
            "python"
        };
        let create_and_install = if use_uv {
            format!(
                "uv venv \"$STAGE/venv\" && uv pip install --python \"$STAGE/venv/bin/python\" --upgrade {quoted_pkgs}"
            )
        } else {
            format!(
                "{py} -m venv \"$STAGE/venv\" && \"$STAGE/venv/bin/pip\" install --upgrade {quoted_pkgs}"
            )
        };
        format!(
            "set -e; {sys_path}; SBX={sbx_q}; STAGE=\"$SBX/.staging-$$\"; mkdir -p \"$STAGE\" \"$SBX/bin\"; \
trap 'rm -rf \"$STAGE\"' EXIT; \
{create_and_install}; \
[ -x \"$STAGE/venv/bin/{binary}\" ] || {{ echo \"Installed binary `{binary}` not found in venv\" >&2; exit 1; }}; \
rm -rf \"$SBX/venv.old\"; \
if [ -d \"$SBX/venv\" ]; then mv \"$SBX/venv\" \"$SBX/venv.old\"; fi; \
mv \"$STAGE/venv\" \"$SBX/venv\"; \
ln -sf \"../venv/bin/{binary}\" \"$SBX/bin/{binary}\"; \
rm -rf \"$SBX/venv.old\""
        )
    }

    pub fn build_npm_sandbox_install(
        pkgs: &[String],
        binary: &str,
        sandbox_dir: &str,
    ) -> String {
        let sbx_q = sh_path(sandbox_dir);
        let quoted_pkgs = pkgs.iter().map(|p| sh_quote(p)).collect::<Vec<_>>().join(" ");
        let sys_path = system_path_prefix(&[]);
        format!(
            "set -e; {sys_path}; SBX={sbx_q}; STAGE=\"$SBX/.staging-$$\"; mkdir -p \"$STAGE/npm\" \"$SBX/bin\"; \
trap 'rm -rf \"$STAGE\"' EXIT; \
npm install --prefix \"$STAGE/npm\" --no-save --no-audit --no-fund {quoted_pkgs}; \
[ -x \"$STAGE/npm/node_modules/.bin/{binary}\" ] || {{ echo \"Installed binary `{binary}` not found in npm sandbox\" >&2; exit 1; }}; \
rm -rf \"$SBX/npm.old\"; \
if [ -d \"$SBX/npm\" ]; then mv \"$SBX/npm\" \"$SBX/npm.old\"; fi; \
mv \"$STAGE/npm\" \"$SBX/npm\"; \
ln -sf \"../npm/node_modules/.bin/{binary}\" \"$SBX/bin/{binary}\"; \
rm -rf \"$SBX/npm.old\""
        )
    }

    pub fn build_go_sandbox_install(spec: &str, binary: &str, sandbox_dir: &str) -> String {
        let sbx_q = sh_path(sandbox_dir);
        let spec_q = sh_quote(spec);
        let sys_path = system_path_prefix(&[]);
        format!(
            "set -e; {sys_path}; SBX={sbx_q}; STAGE=\"$SBX/.staging-$$\"; mkdir -p \"$STAGE/bin\" \"$SBX/bin\"; \
trap 'rm -rf \"$STAGE\"' EXIT; \
GOBIN=\"$STAGE/bin\" go install {spec_q}; \
[ -x \"$STAGE/bin/{binary}\" ] || {{ echo \"Compiled binary `{binary}` not found\" >&2; exit 1; }}; \
mv -f \"$STAGE/bin/{binary}\" \"$SBX/bin/{binary}\""
        )
    }

    pub fn build_cargo_sandbox_install(
        pkg: &str,
        version: Option<&str>,
        binary: &str,
        sandbox_dir: &str,
    ) -> String {
        let sbx_q = sh_path(sandbox_dir);
        let pkg_q = sh_quote(pkg);
        let ver_flag = version
            .map(|v| format!(" --version {}", sh_quote(v)))
            .unwrap_or_default();
        let sys_path = system_path_prefix(&[]);
        format!(
            "set -e; {sys_path}; SBX={sbx_q}; STAGE=\"$SBX/.staging-$$\"; mkdir -p \"$STAGE/cargo\" \"$SBX/bin\"; \
trap 'rm -rf \"$STAGE\"' EXIT; \
cargo install --root \"$STAGE/cargo\" --force{ver_flag} {pkg_q}; \
[ -x \"$STAGE/cargo/bin/{binary}\" ] || {{ echo \"Compiled binary `{binary}` not found\" >&2; exit 1; }}; \
mv -f \"$STAGE/cargo/bin/{binary}\" \"$SBX/bin/{binary}\""
        )
    }

    pub fn build_package_install_command(
        manager: PackageManager,
        pkgs: &[String],
        use_sudo: bool,
        env: &TargetEnvironment,
    ) -> String {
        let quoted: Vec<String> = pkgs.iter().map(|p| sh_quote(p)).collect();
        let pkg_list = quoted.join(" ");
        let sudo = if use_sudo { "sudo " } else { "" };
        let path = system_path_prefix(&[]);

        let body = match manager {
            PackageManager::Rustup => format!("rustup component add {pkg_list}"),
            PackageManager::Cargo => format!("cargo install {pkg_list}"),
            PackageManager::Go => quoted
                .iter()
                .map(|p| format!("go install {p}"))
                .collect::<Vec<_>>()
                .join(" && "),
            PackageManager::Npm => format!("npm install -g {pkg_list}"),
            PackageManager::Pnpm => format!("pnpm add -g {pkg_list}"),
            PackageManager::Yarn => format!("yarn global add {pkg_list}"),
            PackageManager::Uv => quoted
                .iter()
                .map(|p| format!("uv tool install {p}"))
                .collect::<Vec<_>>()
                .join(" && "),
            PackageManager::Pipx => quoted
                .iter()
                .map(|p| format!("pipx install {p}"))
                .collect::<Vec<_>>()
                .join(" && "),
            PackageManager::Pip => {
                let pip = if !env.probed || env.has_tool("pip3") {
                    "pip3"
                } else {
                    "pip"
                };
                format!("{pip} install --user {pkg_list}")
            }
            PackageManager::Apt => {
                format!("{sudo}apt-get update && {sudo}apt-get install -y {pkg_list}")
            }
            PackageManager::Dnf => format!("{sudo}dnf install -y {pkg_list}"),
            PackageManager::Pacman => format!("{sudo}pacman -Sy --noconfirm {pkg_list}"),
            PackageManager::Apk => format!("{sudo}apk add --no-cache {pkg_list}"),
            PackageManager::Zypper => format!("{sudo}zypper install -y {pkg_list}"),
            PackageManager::Brew => format!("brew install {pkg_list}"),
            PackageManager::Winget | PackageManager::Scoop | PackageManager::Choco => String::new(),
        };
        if body.is_empty() {
            return String::new();
        }
        format!("{path}; {body}")
    }
}

// =============================================================================
// Windows Platform Adapter (PowerShell / cmd)
// =============================================================================
mod windows_adapter {
    use std::collections::BTreeMap;

    use super::{ArchiveFormat, LspBinarySource, PackageManager, ReleaseAsset, first_command_token};

    pub const REMOTE_PROBE_CMD: &str = concat!(
        "powershell -NoLogo -NoProfile -NonInteractive -Command \"",
        "$arch = $env:PROCESSOR_ARCHITECTURE; ",
        "Write-Output 'YARE_OS=windows'; ",
        "Write-Output ('YARE_ARCH=' + $arch); ",
        "Write-Output ('YARE_HOME=' + $env:USERPROFILE); ",
        "$lspRoot = Join-Path $env:LOCALAPPDATA 'yare\\lsp'; ",
        "Write-Output ('YARE_LSP_ROOT=' + $lspRoot); ",
        "$env:PATH = (Join-Path $env:USERPROFILE '.cargo\\bin') + ';' + (Join-Path $env:USERPROFILE 'go\\bin') + ';' + (Join-Path $env:USERPROFILE 'scoop\\shims') + ';' + $env:PATH; ",
        "$found = @(); ",
        "foreach ($t in @('rustup','cargo','go','npm','pnpm','yarn','uv','pipx','pip','python','winget','scoop','choco','curl','tar')) { ",
        "if (Get-Command $t -ErrorAction SilentlyContinue) { $found += $t } }; ",
        "Write-Output ('YARE_TOOLS=' + ($found -join ' '))\""
    );

    fn ps_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "''"))
    }

    fn ps_path(s: &str) -> String {
        if let Some(rest) = s.strip_prefix("%LOCALAPPDATA%\\") {
            format!("(Join-Path $env:LOCALAPPDATA {})", ps_quote(rest))
        } else {
            ps_quote(s)
        }
    }

    fn ps_wrap(body: &str) -> String {
        format!(
            "powershell -NoLogo -NoProfile -NonInteractive -Command \"{}\"",
            body.replace('"', "\\\"")
        )
    }

    fn cmd_system_path_prefix(extra_paths: &[String]) -> String {
        let mut dirs: Vec<String> = Vec::new();
        for p in extra_paths {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                dirs.push(trimmed.to_string());
            }
        }
        dirs.extend([
            "%USERPROFILE%\\.cargo\\bin".to_string(),
            "%USERPROFILE%\\go\\bin".to_string(),
            "%USERPROFILE%\\scoop\\shims".to_string(),
        ]);
        format!("set \"PATH={};%PATH%\"", dirs.join(";"))
    }

    pub fn build_launch_command(
        candidates: &[String],
        env_vars: &BTreeMap<String, String>,
        extra_paths: &[String],
        sandbox_bin: Option<&str>,
        source: LspBinarySource,
    ) -> String {
        let mut env_set = String::new();
        for (k, v) in env_vars {
            if !k.trim().is_empty() {
                env_set.push_str(&format!(" && set \"{}={}\"", k.trim(), v.replace('"', "")));
            }
        }

        if source == LspBinarySource::Sandbox {
            let sbx = sandbox_bin.unwrap_or("%LOCALAPPDATA%\\yare\\lsp\\unknown\\bin");
            let mut chain = String::new();
            for (idx, full) in candidates.iter().enumerate() {
                let Some(bin) = first_command_token(full) else {
                    continue;
                };
                let rest = full[bin.len()..].trim();
                let exe_base = bin.strip_suffix(".exe").unwrap_or(bin);
                let run_exe = if rest.is_empty() {
                    format!(
                        "(if exist \"{sbx}\\{exe_base}.exe\" (\"{sbx}\\{exe_base}.exe\") else if exist \"{sbx}\\{exe_base}.cmd\" (call \"{sbx}\\{exe_base}.cmd\") else exit /b 127)"
                    )
                } else {
                    format!(
                        "(if exist \"{sbx}\\{exe_base}.exe\" (\"{sbx}\\{exe_base}.exe\" {rest}) else if exist \"{sbx}\\{exe_base}.cmd\" (call \"{sbx}\\{exe_base}.cmd\" {rest}) else exit /b 127)"
                    )
                };
                if idx == 0 {
                    chain.push_str(&run_exe);
                } else {
                    chain.push_str(&format!(" || {run_exe}"));
                }
            }
            return format!("{}{env_set} && ({chain})", cmd_system_path_prefix(extra_paths));
        }

        let mut prefix = cmd_system_path_prefix(extra_paths);
        if source == LspBinarySource::Auto
            && let Some(sbx) = sandbox_bin
        {
            prefix.push_str(&format!(" && set \"PATH={sbx};%PATH%\""));
        }
        prefix.push_str(&env_set);

        if candidates.len() <= 1 {
            let single = candidates.first().map(String::as_str).unwrap_or("");
            return format!("{prefix} && {single}");
        }

        let mut chain = String::new();
        for (idx, full) in candidates.iter().enumerate() {
            let Some(bin) = first_command_token(full) else {
                continue;
            };
            if idx == 0 {
                chain.push_str(&format!("(where \"{bin}\" >NUL 2>&1 && {full})"));
            } else {
                chain.push_str(&format!(" || (where \"{bin}\" >NUL 2>&1 && {full})"));
            }
        }
        format!("{prefix} && ({chain})")
    }

    pub fn build_dual_binary_probe_command(
        bins: &[String],
        version_args: &[String],
        extra_paths: &[String],
        sandbox_bin: Option<&str>,
    ) -> String {
        if bins.is_empty() {
            return "exit /b 0".to_string();
        }
        let bin_arr = bins
            .iter()
            .map(|b| ps_quote(b))
            .collect::<Vec<_>>()
            .join(",");
        let vargs_arr = version_args
            .iter()
            .map(|a| ps_quote(a))
            .collect::<Vec<_>>()
            .join(",");
        let extra_join = extra_paths
            .iter()
            .map(|p| ps_quote(p))
            .collect::<Vec<_>>()
            .join(",");
        let sbx_expr = sandbox_bin
            .map(ps_path)
            .unwrap_or_else(|| "''".to_string());

        let body = format!(
            "$extra=@({extra_join}); \
$env:PATH=(($extra + @((Join-Path $env:USERPROFILE '.cargo\\bin'),(Join-Path $env:USERPROFILE 'go\\bin'),(Join-Path $env:USERPROFILE 'scoop\\shims'))) -join ';') + ';' + $env:PATH; \
$bins=@({bin_arr}); $vargs=@({vargs_arr}); \
foreach ($b in $bins) {{ $c=Get-Command $b -ErrorAction SilentlyContinue; if ($c) {{ Write-Output ('YARE_SYS_PATH=' + $c.Source); $v=(& $c.Source @vargs 2>&1 | Select-Object -First 1); Write-Output ('YARE_SYS_VER=' + $v); break }} }}; \
$sbx={sbx_expr}; if ($sbx -and (Test-Path $sbx)) {{ foreach ($b in $bins) {{ $base=$b -replace '\\.exe$',''; foreach ($cand in @((Join-Path $sbx ($base + '.exe')),(Join-Path $sbx ($base + '.cmd')))) {{ if (Test-Path $cand) {{ Write-Output ('YARE_SBX_PATH=' + $cand); $v=(& $cand @vargs 2>&1 | Select-Object -First 1); Write-Output ('YARE_SBX_VER=' + $v); break }} }} }} }}"
        );
        ps_wrap(&body)
    }

    pub fn build_sandbox_uninstall_command(sandbox_dir: &str) -> String {
        let body = format!(
            "$d={}; if (Test-Path $d) {{ Remove-Item -Recurse -Force $d }}",
            ps_path(sandbox_dir)
        );
        ps_wrap(&body)
    }

    pub fn build_github_release_sandbox_install(
        repo: &str,
        tag: Option<&str>,
        binary: &str,
        asset: &ReleaseAsset,
        sandbox_dir: &str,
    ) -> (String, Option<String>) {
        let base = binary.strip_suffix(".exe").unwrap_or(binary);
        let bin_name = format!("{base}.exe");
        let bin_in_archive = asset
            .bin_path
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&bin_name);
        let sbx_expr = ps_path(sandbox_dir);

        let url_expr = if let Some(file) = asset.file.as_deref().filter(|s| !s.is_empty()) {
            let url = match tag.map(str::trim).filter(|t| !t.is_empty() && *t != "latest") {
                Some(t) => format!("https://github.com/{repo}/releases/download/{t}/{file}"),
                None => format!("https://github.com/{repo}/releases/latest/download/{file}"),
            };
            format!("$url = {}", ps_quote(&url))
        } else if let Some(pat) = asset.asset_pattern.as_deref().filter(|s| !s.is_empty()) {
            let api_url = match tag.map(str::trim).filter(|t| !t.is_empty() && *t != "latest") {
                Some(t) => format!("https://api.github.com/repos/{repo}/releases/tags/{t}"),
                None => format!("https://api.github.com/repos/{repo}/releases/latest"),
            };
            format!(
                "$rel = Invoke-RestMethod -Uri {}; $url = ($rel.assets | Where-Object {{ $_.name -match {} }} | Select-Object -First 1).browser_download_url; if (-not $url) {{ throw 'Matching GitHub asset not found' }}",
                ps_quote(&api_url),
                ps_quote(pat)
            )
        } else {
            return (
                String::new(),
                Some("GitHub release asset missing `file` or `asset_pattern`".to_string()),
            );
        };

        let extract_step = match asset.archive {
            ArchiveFormat::Raw => format!(
                "Invoke-WebRequest -Uri $url -OutFile (Join-Path $dist {})",
                ps_quote(&bin_name)
            ),
            ArchiveFormat::Zip => {
                "$zip=Join-Path $stage 'asset.zip'; Invoke-WebRequest -Uri $url -OutFile $zip; Expand-Archive -Path $zip -DestinationPath $dist -Force".to_string()
            }
            ArchiveFormat::Gz | ArchiveFormat::TarGz | ArchiveFormat::TarXz => {
                return (
                    String::new(),
                    Some("Use `.zip` or raw `.exe` asset format on Windows".to_string()),
                );
            }
        };

        let body = format!(
            "$ErrorActionPreference='Stop'; $sbx={sbx_expr}; $stage=Join-Path $sbx ('.staging-' + [guid]::NewGuid()); $dist=Join-Path $stage 'dist'; $binDir=Join-Path $sbx 'bin'; \
New-Item -ItemType Directory -Force -Path $dist, $binDir | Out-Null; \
try {{ {url_expr}; {extract_step}; \
$src=Get-ChildItem -Path $dist -Recurse -File | Where-Object {{ $_.FullName -like {} -or $_.Name -eq {} }} | Select-Object -First 1; \
if (-not $src) {{ throw 'Binary not found in archive' }}; \
$rel=$src.FullName.Substring($dist.Length).TrimStart('\\','/'); \
$cur=Join-Path $sbx 'current'; $old=Join-Path $sbx 'current.old'; \
if (Test-Path $old) {{ Remove-Item -Recurse -Force $old }}; \
if (Test-Path $cur) {{ Move-Item $cur $old }}; \
Move-Item $dist $cur; \
$target=Join-Path $cur $rel; \
Set-Content -Encoding Ascii (Join-Path $binDir {}) ('@echo off' + [Environment]::NewLine + '\"' + $target + '\" %*'); \
if (Test-Path $old) {{ Remove-Item -Recurse -Force $old }} \
}} finally {{ Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue }}",
            ps_quote(&format!("*{bin_in_archive}")),
            ps_quote(&bin_name),
            ps_quote(&format!("{base}.cmd")),
        );

        (ps_wrap(&body), None)
    }

    pub fn build_python_venv_sandbox_install(
        pkgs: &[String],
        binary: &str,
        sandbox_dir: &str,
        use_uv: bool,
    ) -> String {
        let base = binary.strip_suffix(".exe").unwrap_or(binary);
        let sbx_expr = ps_path(sandbox_dir);
        let pkg_args = pkgs
            .iter()
            .map(|p| ps_quote(p))
            .collect::<Vec<_>>()
            .join(",");
        let install_step = if use_uv {
            format!(
                "& uv venv $venv; & uv pip install --python (Join-Path $venv 'Scripts\\python.exe') --upgrade @({pkg_args})"
            )
        } else {
            format!(
                "& python -m venv $venv; & (Join-Path $venv 'Scripts\\pip.exe') install --upgrade @({pkg_args})"
            )
        };
        let body = format!(
            "$ErrorActionPreference='Stop'; $sbx={sbx_expr}; $stage=Join-Path $sbx ('.staging-' + [guid]::NewGuid()); $venv=Join-Path $stage 'venv'; $binDir=Join-Path $sbx 'bin'; \
New-Item -ItemType Directory -Force -Path $stage, $binDir | Out-Null; \
try {{ {install_step}; \
$exe=Join-Path $venv ('Scripts\\' + {}); if (-not (Test-Path $exe)) {{ throw 'Installed binary not found in venv' }}; \
$cur=Join-Path $sbx 'venv'; $old=Join-Path $sbx 'venv.old'; \
if (Test-Path $old) {{ Remove-Item -Recurse -Force $old }}; \
if (Test-Path $cur) {{ Move-Item $cur $old }}; \
Move-Item $venv $cur; \
$target=Join-Path $cur ('Scripts\\' + {}); \
Set-Content -Encoding Ascii (Join-Path $binDir {}) ('@echo off' + [Environment]::NewLine + '\"' + $target + '\" %*'); \
if (Test-Path $old) {{ Remove-Item -Recurse -Force $old }} \
}} finally {{ Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue }}",
            ps_quote(&format!("{base}.exe")),
            ps_quote(&format!("{base}.exe")),
            ps_quote(&format!("{base}.cmd")),
        );
        ps_wrap(&body)
    }

    pub fn build_npm_sandbox_install(pkgs: &[String], binary: &str, sandbox_dir: &str) -> String {
        let base = binary.strip_suffix(".cmd").unwrap_or(binary);
        let sbx_expr = ps_path(sandbox_dir);
        let pkg_args = pkgs
            .iter()
            .map(|p| ps_quote(p))
            .collect::<Vec<_>>()
            .join(",");
        let body = format!(
            "$ErrorActionPreference='Stop'; $sbx={sbx_expr}; $stage=Join-Path $sbx ('.staging-' + [guid]::NewGuid()); $npmDir=Join-Path $stage 'npm'; $binDir=Join-Path $sbx 'bin'; \
New-Item -ItemType Directory -Force -Path $npmDir, $binDir | Out-Null; \
try {{ & npm install --prefix $npmDir --no-save --no-audit --no-fund @({pkg_args}); \
$shim=Join-Path $npmDir ('node_modules\\.bin\\' + {}); if (-not (Test-Path $shim)) {{ throw 'Installed binary not found in npm sandbox' }}; \
$cur=Join-Path $sbx 'npm'; $old=Join-Path $sbx 'npm.old'; \
if (Test-Path $old) {{ Remove-Item -Recurse -Force $old }}; \
if (Test-Path $cur) {{ Move-Item $cur $old }}; \
Move-Item $npmDir $cur; \
$target=Join-Path $cur ('node_modules\\.bin\\' + {}); \
Set-Content -Encoding Ascii (Join-Path $binDir {}) ('@echo off' + [Environment]::NewLine + 'call \"' + $target + '\" %*'); \
if (Test-Path $old) {{ Remove-Item -Recurse -Force $old }} \
}} finally {{ Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue }}",
            ps_quote(&format!("{base}.cmd")),
            ps_quote(&format!("{base}.cmd")),
            ps_quote(&format!("{base}.cmd")),
        );
        ps_wrap(&body)
    }

    pub fn build_go_sandbox_install(spec: &str, binary: &str, sandbox_dir: &str) -> String {
        let base = binary.strip_suffix(".exe").unwrap_or(binary);
        let exe_name = format!("{base}.exe");
        let sbx_expr = ps_path(sandbox_dir);
        let body = format!(
            "$ErrorActionPreference='Stop'; $sbx={sbx_expr}; $stage=Join-Path $sbx ('.staging-' + [guid]::NewGuid()); $sbin=Join-Path $stage 'bin'; $binDir=Join-Path $sbx 'bin'; \
New-Item -ItemType Directory -Force -Path $sbin, $binDir | Out-Null; \
try {{ $env:GOBIN=$sbin; & go install {}; \
$built=Join-Path $sbin {}; if (-not (Test-Path $built)) {{ throw 'Compiled Go binary not found' }}; \
Move-Item -Force $built (Join-Path $binDir {}) \
}} finally {{ Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue }}",
            ps_quote(spec),
            ps_quote(&exe_name),
            ps_quote(&exe_name),
        );
        ps_wrap(&body)
    }

    pub fn build_cargo_sandbox_install(
        pkg: &str,
        version: Option<&str>,
        binary: &str,
        sandbox_dir: &str,
    ) -> String {
        let base = binary.strip_suffix(".exe").unwrap_or(binary);
        let exe_name = format!("{base}.exe");
        let sbx_expr = ps_path(sandbox_dir);
        let ver_args = version
            .map(|v| format!("'--version', {}, ", ps_quote(v)))
            .unwrap_or_default();
        let body = format!(
            "$ErrorActionPreference='Stop'; $sbx={sbx_expr}; $stage=Join-Path $sbx ('.staging-' + [guid]::NewGuid()); $croot=Join-Path $stage 'cargo'; $binDir=Join-Path $sbx 'bin'; \
New-Item -ItemType Directory -Force -Path $croot, $binDir | Out-Null; \
try {{ & cargo install --root $croot --force @({ver_args}{}); \
$built=Join-Path $croot ('bin\\' + {}); if (-not (Test-Path $built)) {{ throw 'Compiled Cargo binary not found' }}; \
Move-Item -Force $built (Join-Path $binDir {}) \
}} finally {{ Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue }}",
            ps_quote(pkg),
            ps_quote(&exe_name),
            ps_quote(&exe_name),
        );
        ps_wrap(&body)
    }

    pub fn build_package_install_command(manager: PackageManager, pkgs: &[String]) -> String {
        let pkg_list = pkgs.join(" ");
        match manager {
            PackageManager::Rustup => format!("rustup component add {pkg_list}"),
            PackageManager::Cargo => format!("cargo install {pkg_list}"),
            PackageManager::Go => pkgs
                .iter()
                .map(|p| format!("go install {p}"))
                .collect::<Vec<_>>()
                .join(" && "),
            PackageManager::Npm => format!("npm install -g {pkg_list}"),
            PackageManager::Pnpm => format!("pnpm add -g {pkg_list}"),
            PackageManager::Yarn => format!("yarn global add {pkg_list}"),
            PackageManager::Uv => pkgs
                .iter()
                .map(|p| format!("uv tool install {p}"))
                .collect::<Vec<_>>()
                .join(" && "),
            PackageManager::Pipx => pkgs
                .iter()
                .map(|p| format!("pipx install {p}"))
                .collect::<Vec<_>>()
                .join(" && "),
            PackageManager::Pip => format!("pip install --user {pkg_list}"),
            PackageManager::Winget => pkgs
                .iter()
                .map(|p| format!("winget install -e --id {p}"))
                .collect::<Vec<_>>()
                .join(" && "),
            PackageManager::Scoop => format!("scoop install {pkg_list}"),
            PackageManager::Choco => format!("choco install -y {pkg_list}"),
            PackageManager::Apt
            | PackageManager::Dnf
            | PackageManager::Pacman
            | PackageManager::Apk
            | PackageManager::Zypper
            | PackageManager::Brew => String::new(),
        }
    }
}
