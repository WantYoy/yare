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

/// Probed capabilities and paths of either the local machine or the connected remote host.
///
/// All OS-specific shell quoting, PATH assembly, and installer script synthesis are isolated
/// inside this module so core plugin/LSP code remains platform-neutral.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetEnvironment {
    pub os: HostOs,
    pub arch: HostArch,
    /// Linux distribution identifier from `/etc/os-release` (e.g. `"ubuntu"`, `"fedora"`, `"arch"`).
    pub distro: Option<String>,
    pub is_root: bool,
    pub has_sudo: bool,
    pub home_dir: Option<String>,
    /// Managed binary directory on the target host where yare-installed LSP binaries live
    /// (e.g. `~/.local/share/yare/bin` on Unix or `%LOCALAPPDATA%\yare\bin` on Windows).
    pub managed_bin_dir: Option<String>,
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
        let managed_bin_dir = local_managed_bin_dir(os, home.as_deref());
        let distro = if os == HostOs::Linux {
            detect_local_linux_distro()
        } else {
            None
        };

        let mut search_dirs: Vec<PathBuf> = Vec::new();
        if let Some(ref m) = managed_bin_dir {
            search_dirs.push(PathBuf::from(m));
        }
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
            managed_bin_dir,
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
            managed_bin_dir: None,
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
                        | "pipx"
                        | "pip3"
                        | "pip"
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

/// Supported cross-platform toolchains and OS package managers for `[[lsp.install]]` (`kind = "package"`).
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
            Self::Pip => &["pip3", "pip"], // any one suffices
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
    /// Uses direct `releases/latest/download/<file>` without GitHub API rate limits.
    #[serde(default)]
    pub file: Option<String>,
    /// Regex matched against release asset `browser_download_url` via the GitHub Releases API
    /// when filenames embed version numbers (e.g. `"clangd-linux-.*\\.zip"`).
    #[serde(default)]
    pub asset_pattern: Option<String>,
    /// Archive packaging format (`"raw"` | `"gz"` | `"zip"` | `"tar_gz"` | `"tar_xz"`).
    #[serde(default)]
    pub archive: ArchiveFormat,
    /// Optional relative path or filename inside the extracted archive (defaults to `binary`).
    #[serde(default)]
    pub bin_path: Option<String>,
}

/// Declarative, environment-aware LSP installation strategy in `plugin.toml` (`[[lsp.install]]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LspInstallMethod {
    /// Install via a toolchain or OS package manager (e.g. `rustup`, `go`, `uv`, `npm`, `apt`, `winget`).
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
    /// Download a prebuilt binary or archive from GitHub Releases into the target host's managed
    /// `yare` binary directory (no root or language toolchain required).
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
    /// Custom shell command gated by target OS, architecture, and required tools.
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
    },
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
    pub command: String,
    pub available: bool,
    pub recommended: bool,
    /// When `true` (e.g. requires `sudo`), prefer running in the interactive terminal PTY.
    /// When `false`, safe to run as a managed non-interactive background install with auto-restart.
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
    let mut managed_bin_dir = None;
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
            "YARE_MANAGED_BIN" if !v.is_empty() => {
                managed_bin_dir = Some(v.to_string());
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

    if managed_bin_dir.is_none()
        && let Some(ref home) = home_dir
    {
        managed_bin_dir = Some(default_managed_bin_dir_for(os, home));
    }
    let has_sudo = os.is_unix_like() && available_tools.contains("sudo");

    TargetEnvironment {
        os,
        arch,
        distro,
        is_root,
        has_sudo,
        home_dir,
        managed_bin_dir,
        available_tools,
        probed: true,
    }
}

/// Builds a platform-adapted command line to launch the LSP server over stdio on `env`.
pub fn build_launch_command(lsp: &PluginLspConfig, env: &TargetEnvironment) -> String {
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

    if env.os == HostOs::Windows {
        windows_adapter::build_launch_command(&candidates, &merged_env, &lsp.extra_paths, env)
    } else {
        unix_adapter::build_launch_command(&candidates, &merged_env, &lsp.extra_paths, env)
    }
}

/// Builds a fast command that checks whether the primary or any fallback LSP executable exists on `env`.
/// When found, stdout prints the resolved executable path and exits 0; otherwise exits non-zero.
pub fn build_binary_check_command(lsp: &PluginLspConfig, env: &TargetEnvironment) -> String {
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
    if env.os == HostOs::Windows {
        windows_adapter::build_binary_check_command(&bins, &lsp.extra_paths, env)
    } else {
        unix_adapter::build_binary_check_command(&bins, &lsp.extra_paths, env)
    }
}

/// Evaluates every `[[lsp.install]]` strategy declared by `lsp` against `env`.
/// Available methods keep their plugin priority order, with the first available method marked
/// `recommended = true`.
pub fn resolve_install_plans(
    lsp: &PluginLspConfig,
    env: &TargetEnvironment,
) -> Vec<ResolvedInstallPlan> {
    let mut plans = Vec::with_capacity(lsp.install.len());
    for method in &lsp.install {
        plans.push(resolve_single_install_method(method, env));
    }

    // Mark the first available method as recommended (respecting plugin priority order).
    if let Some(first_avail) = plans.iter_mut().find(|p| p.available) {
        first_avail.recommended = true;
    }
    plans
}

fn resolve_single_install_method(
    method: &LspInstallMethod,
    env: &TargetEnvironment,
) -> ResolvedInstallPlan {
    match method {
        LspInstallMethod::Package {
            manager,
            package,
            packages,
            label,
            os,
            interactive,
        } => {
            let mut pkgs: Vec<String> = Vec::new();
            if let Some(p) = package.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                pkgs.push(p.to_string());
            }
            for p in packages {
                let t = p.trim();
                if !t.is_empty() && !pkgs.iter().any(|x| x == t) {
                    pkgs.push(t.to_string());
                }
            }
            let default_label = format!("Install via {} ({})", manager.label(), pkgs.join(", "));
            let display_label = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or(default_label);

            let os_ok =
                manager.supported_os(env.os) && (os.is_empty() || os.contains(&env.os));
            if !os_ok {
                return ResolvedInstallPlan {
                    label: display_label,
                    badge: manager.label().to_string(),
                    command: String::new(),
                    available: false,
                    recommended: false,
                    interactive: false,
                    reason: Some(format!("Not applicable on {}", env.os.display_name())),
                };
            }
            if pkgs.is_empty() {
                return ResolvedInstallPlan {
                    label: display_label,
                    badge: manager.label().to_string(),
                    command: String::new(),
                    available: false,
                    recommended: false,
                    interactive: false,
                    reason: Some("No package name declared in plugin.toml".to_string()),
                };
            }

            let req = manager.required_tools();
            let tool_present = !env.probed || req.iter().any(|t| env.has_tool(t));
            let need_sudo =
                env.os.is_unix_like() && manager.needs_root_on_unix() && !env.is_root;
            let sudo_ok = !need_sudo || !env.probed || env.has_sudo;

            let command = if env.os == HostOs::Windows {
                windows_adapter::build_package_install_command(*manager, &pkgs, env)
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
                command,
                available,
                recommended: false,
                interactive: is_interactive,
                reason,
            }
        }
        LspInstallMethod::GithubRelease {
            repo,
            tag,
            binary,
            label,
            assets,
        } => {
            let display_label = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("Download prebuilt `{binary}` from GitHub ({repo})"));
            let pkey = env.platform_key();
            let Some(asset) = assets.get(&pkey) else {
                return ResolvedInstallPlan {
                    label: display_label,
                    badge: "GitHub Release".to_string(),
                    command: String::new(),
                    available: false,
                    recommended: false,
                    interactive: false,
                    reason: Some(format!("No prebuilt asset declared for `{pkey}`")),
                };
            };

            let (command, missing_tool) = if env.os == HostOs::Windows {
                windows_adapter::build_github_release_install_command(
                    repo,
                    tag.as_deref(),
                    binary,
                    asset,
                    env,
                )
            } else {
                unix_adapter::build_github_release_install_command(
                    repo,
                    tag.as_deref(),
                    binary,
                    asset,
                    env,
                )
            };

            let available = !command.is_empty() && missing_tool.is_none();
            ResolvedInstallPlan {
                label: display_label,
                badge: "GitHub Release".to_string(),
                command,
                available,
                recommended: false,
                interactive: false,
                reason: missing_tool,
            }
        }
        LspInstallMethod::Command {
            label,
            command,
            os,
            arch,
            requires,
            interactive,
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
                command: command.trim().to_string(),
                available,
                recommended: false,
                interactive: *interactive,
                reason,
            }
        }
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

fn default_managed_bin_dir_for(os: HostOs, home: &str) -> String {
    let trimmed = home.trim_end_matches(['/', '\\']);
    if os == HostOs::Windows {
        format!("{trimmed}\\AppData\\Local\\yare\\bin")
    } else {
        format!("{trimmed}/.local/share/yare/bin")
    }
}

fn local_managed_bin_dir(os: HostOs, home: Option<&std::path::Path>) -> Option<String> {
    if os == HostOs::Windows {
        dirs::data_local_dir()
            .map(|d| d.join("yare").join("bin"))
            .or_else(|| home.map(|h| h.join("AppData").join("Local").join("yare").join("bin")))
            .map(|p| p.to_string_lossy().into_owned())
    } else {
        home.map(|h| {
            h.join(".local")
                .join("share")
                .join("yare")
                .join("bin")
                .to_string_lossy()
                .into_owned()
        })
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

    use super::{ArchiveFormat, PackageManager, ReleaseAsset, TargetEnvironment, first_command_token};

    pub const REMOTE_PROBE_CMD: &str = concat!(
        "PATH=\"$HOME/.local/share/yare/bin:$HOME/.cargo/bin:$HOME/go/bin:$HOME/.local/bin:/usr/local/go/bin:/opt/homebrew/bin:/usr/local/bin:$PATH\"; ",
        "echo \"YARE_OS=$(uname -s 2>/dev/null || echo linux)\"; ",
        "echo \"YARE_ARCH=$(uname -m 2>/dev/null || echo x86_64)\"; ",
        "echo \"YARE_UID=$(id -u 2>/dev/null || echo 1000)\"; ",
        "echo \"YARE_HOME=$HOME\"; ",
        "echo \"YARE_MANAGED_BIN=$HOME/.local/share/yare/bin\"; ",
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

    fn path_prefix(extra_paths: &[String], env: &TargetEnvironment) -> String {
        let mut dirs: Vec<String> = Vec::new();
        if let Some(m) = env.managed_bin_dir.as_deref() {
            dirs.push(m.to_string());
        } else {
            dirs.push("$HOME/.local/share/yare/bin".to_string());
        }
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
        env: &TargetEnvironment,
    ) -> String {
        let mut prefix = path_prefix(extra_paths, env);
        for (k, v) in env_vars {
            if !k.trim().is_empty() {
                prefix.push_str(&format!("; export {}={}", k.trim(), sh_quote(v)));
            }
        }

        if candidates.len() <= 1 {
            let single = candidates.first().map(String::as_str).unwrap_or("");
            return format!("{prefix}; exec {single}");
        }

        let mut script = format!("{prefix}; ");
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

    pub fn build_binary_check_command(
        bins: &[String],
        extra_paths: &[String],
        env: &TargetEnvironment,
    ) -> String {
        let mut script = format!("{}; ", path_prefix(extra_paths, env));
        let checks: Vec<String> = bins
            .iter()
            .map(|b| format!("command -v {}", sh_quote(b)))
            .collect();
        if checks.is_empty() {
            return "exit 1".to_string();
        }
        script.push_str(&checks.join(" || "));
        script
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
        let path = path_prefix(&[], env);

        let body = match manager {
            PackageManager::Rustup => format!("rustup component add {pkg_list}"),
            PackageManager::Cargo => format!("cargo install {pkg_list}"),
            PackageManager::Go => {
                let steps: Vec<String> = quoted
                    .iter()
                    .map(|p| format!("go install {p}"))
                    .collect();
                steps.join(" && ")
            }
            PackageManager::Npm => format!("npm install -g {pkg_list}"),
            PackageManager::Pnpm => format!("pnpm add -g {pkg_list}"),
            PackageManager::Yarn => format!("yarn global add {pkg_list}"),
            PackageManager::Uv => {
                let steps: Vec<String> = quoted
                    .iter()
                    .map(|p| format!("uv tool install {p}"))
                    .collect();
                steps.join(" && ")
            }
            PackageManager::Pipx => {
                let steps: Vec<String> = quoted
                    .iter()
                    .map(|p| format!("pipx install {p}"))
                    .collect();
                steps.join(" && ")
            }
            PackageManager::Pip => {
                let pip = if !env.probed || env.has_tool("pip3") {
                    "pip3"
                } else {
                    "pip"
                };
                format!("{pip} install --user {pkg_list}")
            }
            PackageManager::Apt => format!("{sudo}apt-get update && {sudo}apt-get install -y {pkg_list}"),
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

    pub fn build_github_release_install_command(
        repo: &str,
        tag: Option<&str>,
        binary: &str,
        asset: &ReleaseAsset,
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

        let managed_bin = env
            .managed_bin_dir
            .as_deref()
            .map(sh_quote)
            .unwrap_or_else(|| "\"$HOME/.local/share/yare/bin\"".to_string());
        let target_bin = format!("{managed_bin}/{}", sh_quote(binary));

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

        let cmd = match asset.archive {
            ArchiveFormat::Raw => format!(
                "set -e; mkdir -p {managed_bin}; {url_setup}; {dl}; chmod +x {target_bin}",
                dl = download_to(&target_bin),
            ),
            ArchiveFormat::Gz => format!(
                "set -e; mkdir -p {managed_bin}; TMP=$(mktemp -d); trap 'rm -rf \"$TMP\"' EXIT; {url_setup}; {dl}; gzip -dc \"$TMP/asset.gz\" > {target_bin}; chmod +x {target_bin}",
                dl = download_to("\"$TMP/asset.gz\""),
            ),
            ArchiveFormat::Zip => {
                let unpack = if !env.probed || env.has_tool("unzip") {
                    "unzip -qo \"$TMP/asset.zip\" -d \"$TMP/out\"".to_string()
                } else {
                    "python3 -m zipfile -e \"$TMP/asset.zip\" \"$TMP/out\"".to_string()
                };
                format!(
                    "set -e; mkdir -p {managed_bin}; TMP=$(mktemp -d); trap 'rm -rf \"$TMP\"' EXIT; {url_setup}; {dl}; {unpack}; SRC=$(find \"$TMP/out\" -type f -path {pat} | head -n 1); [ -n \"$SRC\" ] || SRC=$(find \"$TMP/out\" -type f -name {bin} | head -n 1); [ -n \"$SRC\" ] || {{ echo \"Binary not found in archive\" >&2; exit 1; }}; cp \"$SRC\" {target_bin}; chmod +x {target_bin}",
                    dl = download_to("\"$TMP/asset.zip\""),
                    pat = sh_quote(&format!("*{bin_in_archive}")),
                    bin = sh_quote(binary),
                )
            }
            ArchiveFormat::TarGz => format!(
                "set -e; mkdir -p {managed_bin}; TMP=$(mktemp -d); trap 'rm -rf \"$TMP\"' EXIT; {url_setup}; {dl}; mkdir -p \"$TMP/out\"; tar -xzf \"$TMP/asset.tgz\" -C \"$TMP/out\"; SRC=$(find \"$TMP/out\" -type f -path {pat} | head -n 1); [ -n \"$SRC\" ] || SRC=$(find \"$TMP/out\" -type f -name {bin} | head -n 1); [ -n \"$SRC\" ] || {{ echo \"Binary not found in archive\" >&2; exit 1; }}; cp \"$SRC\" {target_bin}; chmod +x {target_bin}",
                dl = download_to("\"$TMP/asset.tgz\""),
                pat = sh_quote(&format!("*{bin_in_archive}")),
                bin = sh_quote(binary),
            ),
            ArchiveFormat::TarXz => format!(
                "set -e; mkdir -p {managed_bin}; TMP=$(mktemp -d); trap 'rm -rf \"$TMP\"' EXIT; {url_setup}; {dl}; mkdir -p \"$TMP/out\"; tar -xJf \"$TMP/asset.txz\" -C \"$TMP/out\"; SRC=$(find \"$TMP/out\" -type f -path {pat} | head -n 1); [ -n \"$SRC\" ] || SRC=$(find \"$TMP/out\" -type f -name {bin} | head -n 1); [ -n \"$SRC\" ] || {{ echo \"Binary not found in archive\" >&2; exit 1; }}; cp \"$SRC\" {target_bin}; chmod +x {target_bin}",
                dl = download_to("\"$TMP/asset.txz\""),
                pat = sh_quote(&format!("*{bin_in_archive}")),
                bin = sh_quote(binary),
            ),
        };
        (cmd, None)
    }
}

// =============================================================================
// Windows Platform Adapter (PowerShell / cmd)
// =============================================================================
mod windows_adapter {
    use std::collections::BTreeMap;

    use super::{ArchiveFormat, PackageManager, ReleaseAsset, TargetEnvironment, first_command_token};

    pub const REMOTE_PROBE_CMD: &str = concat!(
        "powershell -NoLogo -NoProfile -NonInteractive -Command \"",
        "$arch = $env:PROCESSOR_ARCHITECTURE; ",
        "Write-Output 'YARE_OS=windows'; ",
        "Write-Output ('YARE_ARCH=' + $arch); ",
        "Write-Output ('YARE_HOME=' + $env:USERPROFILE); ",
        "$mbin = Join-Path $env:LOCALAPPDATA 'yare\\bin'; ",
        "Write-Output ('YARE_MANAGED_BIN=' + $mbin); ",
        "$env:PATH = $mbin + ';' + (Join-Path $env:USERPROFILE '.cargo\\bin') + ';' + (Join-Path $env:USERPROFILE 'go\\bin') + ';' + (Join-Path $env:USERPROFILE 'scoop\\shims') + ';' + $env:PATH; ",
        "$found = @(); ",
        "foreach ($t in @('rustup','cargo','go','npm','pnpm','yarn','uv','pipx','pip','python','winget','scoop','choco','curl','tar')) { ",
        "if (Get-Command $t -ErrorAction SilentlyContinue) { $found += $t } }; ",
        "Write-Output ('YARE_TOOLS=' + ($found -join ' '))\""
    );

    fn ps_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "''"))
    }

    fn cmd_path_prefix(extra_paths: &[String], env: &TargetEnvironment) -> String {
        let mut dirs: Vec<String> = Vec::new();
        if let Some(m) = env.managed_bin_dir.as_deref() {
            dirs.push(m.to_string());
        } else {
            dirs.push("%LOCALAPPDATA%\\yare\\bin".to_string());
        }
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
        env: &TargetEnvironment,
    ) -> String {
        let mut prefix = cmd_path_prefix(extra_paths, env);
        for (k, v) in env_vars {
            if !k.trim().is_empty() {
                prefix.push_str(&format!(" && set \"{}={}\"", k.trim(), v.replace('"', "")));
            }
        }

        if candidates.len() <= 1 {
            let single = candidates.first().map(String::as_str).unwrap_or("");
            return format!("{prefix} && {single}");
        }

        // Chain fallback binaries via `where` checks in cmd.exe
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

    pub fn build_binary_check_command(
        bins: &[String],
        extra_paths: &[String],
        env: &TargetEnvironment,
    ) -> String {
        if bins.is_empty() {
            return "exit /b 1".to_string();
        }
        let prefix = cmd_path_prefix(extra_paths, env);
        let checks: Vec<String> = bins.iter().map(|b| format!("where \"{b}\"")).collect();
        format!("{prefix} && ({})", checks.join(" || "))
    }

    pub fn build_package_install_command(
        manager: PackageManager,
        pkgs: &[String],
        _env: &TargetEnvironment,
    ) -> String {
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

    pub fn build_github_release_install_command(
        repo: &str,
        tag: Option<&str>,
        binary: &str,
        asset: &ReleaseAsset,
        env: &TargetEnvironment,
    ) -> (String, Option<String>) {
        let bin_name = if binary.ends_with(".exe") {
            binary.to_string()
        } else {
            format!("{binary}.exe")
        };
        let bin_in_archive = asset
            .bin_path
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&bin_name);
        let dest_dir = env
            .managed_bin_dir
            .as_deref()
            .map(ps_quote)
            .unwrap_or_else(|| "(Join-Path $env:LOCALAPPDATA 'yare\\bin')".to_string());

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

        let ps_body = match asset.archive {
            ArchiveFormat::Raw => format!(
                "$ErrorActionPreference='Stop'; $dir={dest_dir}; New-Item -ItemType Directory -Force -Path $dir | Out-Null; {url_expr}; Invoke-WebRequest -Uri $url -OutFile (Join-Path $dir {})",
                ps_quote(&bin_name),
            ),
            ArchiveFormat::Zip => format!(
                "$ErrorActionPreference='Stop'; $dir={dest_dir}; New-Item -ItemType Directory -Force -Path $dir | Out-Null; $tmp=Join-Path $env:TEMP ('yare-lsp-' + [guid]::NewGuid()); New-Item -ItemType Directory -Force -Path $tmp | Out-Null; try {{ {url_expr}; $zip=Join-Path $tmp 'asset.zip'; Invoke-WebRequest -Uri $url -OutFile $zip; Expand-Archive -Path $zip -DestinationPath (Join-Path $tmp 'out') -Force; $src=Get-ChildItem -Path (Join-Path $tmp 'out') -Recurse -File | Where-Object {{ $_.FullName -like {} -or $_.Name -eq {} }} | Select-Object -First 1; if (-not $src) {{ throw 'Binary not found in archive' }}; Copy-Item $src.FullName (Join-Path $dir {}) -Force }} finally {{ Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue }}",
                ps_quote(&format!("*{bin_in_archive}")),
                ps_quote(&bin_name),
                ps_quote(&bin_name),
            ),
            ArchiveFormat::Gz | ArchiveFormat::TarGz | ArchiveFormat::TarXz => {
                return (
                    String::new(),
                    Some("Use `.zip` or raw `.exe` asset format on Windows".to_string()),
                );
            }
        };

        (
            format!(
                "powershell -NoLogo -NoProfile -NonInteractive -Command \"{}\"",
                ps_body.replace('"', "\\\"")
            ),
            None,
        )
    }
}
