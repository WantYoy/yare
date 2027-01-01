pub mod catalog;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use catalog::official_catalog;

/// Declarative plugin manifest loaded from `<plugins_dir>/<plugin-dir>/plugin.toml`.
///
/// The IDE core never auto-probes hardcoded language servers; language intelligence
/// is exclusively provided by installed & enabled plugins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub languages: Vec<PluginLanguage>,
    #[serde(default)]
    pub lsp: Option<PluginLspConfig>,
    /// Optional declarative syntax highlighting rules; when present on an enabled plugin,
    /// overrides the IDE's built-in syntax highlighting for all matched languages.
    #[serde(default)]
    pub highlight: Option<PluginHighlightConfig>,
}

fn default_version() -> String {
    "0.1.0".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginLanguage {
    /// Standard LSP `textDocument.languageId` (e.g. `"rust"`, `"python"`, `"typescript"`).
    pub id: String,
    /// File extensions without leading dot (case-insensitive, e.g. `["rs"]`).
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Exact filenames (case-insensitive, e.g. `["Cargo.toml", "Makefile"]`).
    #[serde(default)]
    pub filenames: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginLspConfig {
    /// Executable or command string used to start the language server over stdio.
    pub command: String,
    /// Optional arguments appended to `command`.
    #[serde(default)]
    pub args: Vec<String>,
    /// Optional fallback full commands declared by this plugin (tried in order on Unix if
    /// `command` is not found in PATH, e.g. `["pyright-langserver --stdio", "pylsp"]`).
    #[serde(default)]
    pub fallback_commands: Vec<String>,
    /// Optional LSP `initialize.initializationOptions` table.
    #[serde(default)]
    pub initialization_options: Option<toml::Value>,
    /// Optional extra completion trigger characters.
    #[serde(default)]
    pub trigger_characters: Vec<String>,
    /// Optional shell command the user can trigger from the Extensions panel to install the server.
    #[serde(default)]
    pub install_command: Option<String>,
    /// Short human-readable installation hint shown in the Extensions panel.
    #[serde(default)]
    pub install_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PluginHighlightConfig {
    /// Single-line comment prefixes (e.g. `["//"]`, `["#"]`, `["--"]`).
    #[serde(default)]
    pub line_comments: Vec<String>,
    /// Optional block comment `[open, close]` pair (e.g. `["/*", "*/"]`).
    #[serde(default)]
    pub block_comment: Option<[String; 2]>,
    /// String quote delimiters (defaults to `['"', '\'']` when empty).
    #[serde(default)]
    pub string_delimiters: Vec<char>,
    /// Keywords highlighted with `keyword` scope.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Built-in/primitive types highlighted with `type` scope.
    #[serde(default)]
    pub types: Vec<String>,
    /// Built-in constants (`true`, `false`, `nil`, `null`, etc.).
    #[serde(default)]
    pub constants: Vec<String>,
    /// Optional prefix rules mapping prefixed tokens (e.g. `@decorator`, `$VAR`) to a scope.
    #[serde(default)]
    pub prefix_rules: Vec<PluginPrefixHighlightRule>,
    /// Match keywords/types/constants case-insensitively (useful for SQL, etc.).
    #[serde(default)]
    pub case_insensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginPrefixHighlightRule {
    pub prefix: String,
    pub scope: String,
}

impl PluginHighlightConfig {
    pub fn is_empty(&self) -> bool {
        self.line_comments.is_empty()
            && self.block_comment.is_none()
            && self.keywords.is_empty()
            && self.types.is_empty()
            && self.constants.is_empty()
            && self.prefix_rules.is_empty()
    }
}

impl PluginLspConfig {
    /// Builds the plain command string (`command` + escaped `args`) for display or Windows launch.
    pub fn full_command(&self) -> String {
        let base = self.command.trim();
        if self.args.is_empty() {
            return base.to_string();
        }
        let mut parts = Vec::with_capacity(self.args.len() + 1);
        parts.push(base.to_string());
        for arg in &self.args {
            if arg.chars().any(char::is_whitespace) && !arg.starts_with('"') {
                parts.push(format!("\"{}\"", arg.replace('"', "\\\"")));
            } else {
                parts.push(arg.clone());
            }
        }
        parts.join(" ")
    }

    /// Builds a POSIX shell launcher that adds common user toolchain directories
    /// (`~/.cargo/bin`, `~/go/bin`, `~/.local/bin`, `/usr/local/go/bin`) to `PATH` and tries
    /// `command` followed by any plugin-declared `fallback_commands`.
    pub fn unix_launch_command(&self) -> String {
        let mut candidates = Vec::with_capacity(1 + self.fallback_commands.len());
        candidates.push(self.full_command());
        for fb in &self.fallback_commands {
            let trimmed = fb.trim();
            if !trimmed.is_empty() {
                candidates.push(trimmed.to_string());
            }
        }

        let path_setup =
            "export PATH=\"$HOME/.cargo/bin:$HOME/go/bin:$HOME/.local/bin:/usr/local/go/bin:$PATH\"";
        if candidates.len() == 1 {
            return format!("{path_setup}; exec {}", candidates[0]);
        }

        let mut script = format!("{path_setup}; ");
        let mut bins_tried = Vec::new();
        for (idx, full) in candidates.iter().enumerate() {
            let bin = full.split_whitespace().next().unwrap_or("");
            if bin.is_empty() {
                continue;
            }
            bins_tried.push(bin);
            let kw = if idx == 0 { "if" } else { "elif" };
            script.push_str(&format!(
                "{kw} command -v {bin} >/dev/null 2>&1; then exec {full}; "
            ));
        }
        let missing = bins_tried.join(", ");
        script.push_str(&format!(
            "else echo \"LSP binary not found in PATH (tried: {missing})\" >&2; exit 127; fi"
        ));
        script
    }

    /// Converts TOML `initialization_options` into JSON for the LSP `initialize` request.
    pub fn initialization_options_json(&self) -> Option<Value> {
        self.initialization_options
            .as_ref()
            .and_then(|v| serde_json::to_value(v).ok())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginSource {
    UserDir,
    WorkspaceDir,
}

#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub manifest_path: PathBuf,
    pub source: PluginSource,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct ResolvedLspPlugin {
    pub plugin_id: String,
    pub plugin_name: String,
    pub language_id: String,
    pub command: String,
    pub unix_launch_command: String,
    pub initialization_options: Option<Value>,
    pub trigger_characters: Vec<String>,
    pub install_command: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedHighlightPlugin {
    pub plugin_id: String,
    pub plugin_name: String,
    pub language_id: String,
    pub config: PluginHighlightConfig,
}

#[derive(Debug, Clone, Default)]
pub struct PluginRegistry {
    plugins: Vec<InstalledPlugin>,
    load_errors: Vec<String>,
}

impl PluginRegistry {
    /// Returns `%APPDATA%\yare\plugins` on Windows and `~/.config/yare/plugins` on Linux.
    pub fn user_plugins_dir() -> Result<PathBuf> {
        let base = dirs::config_dir().context("unable to resolve platform config directory")?;
        Ok(base.join("yare").join("plugins"))
    }

    /// Scans user plugins dir (and any optional workspace plugin dirs) without any built-in defaults.
    pub fn discover(
        user_dir: Option<&Path>,
        workspace_dirs: &[PathBuf],
        disabled_ids: &HashSet<String>,
    ) -> Self {
        let mut reg = Self::default();
        let mut seen_ids = HashSet::new();

        // Workspace plugins take precedence over user plugins if both define the same id.
        for dir in workspace_dirs {
            reg.scan_dir(dir, PluginSource::WorkspaceDir, disabled_ids, &mut seen_ids);
        }
        if let Some(dir) = user_dir {
            reg.scan_dir(dir, PluginSource::UserDir, disabled_ids, &mut seen_ids);
        }

        reg.plugins.sort_by_key(|a| a.manifest.name.to_lowercase());
        reg
    }

    fn scan_dir(
        &mut self,
        dir: &Path,
        source: PluginSource,
        disabled_ids: &HashSet<String>,
        seen_ids: &mut HashSet<String>,
    ) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let manifest_path = if path.is_dir() {
                path.join("plugin.toml")
            } else if path.extension().and_then(|e| e.to_str()) == Some("toml") {
                path
            } else {
                continue;
            };
            if !manifest_path.is_file() {
                continue;
            }
            match load_manifest(&manifest_path) {
                Ok(manifest) => {
                    if !seen_ids.insert(manifest.id.clone()) {
                        continue;
                    }
                    let enabled = !disabled_ids.contains(&manifest.id);
                    self.plugins.push(InstalledPlugin {
                        manifest,
                        manifest_path,
                        source,
                        enabled,
                    });
                }
                Err(err) => {
                    let msg = format!("{}: {err:#}", manifest_path.display());
                    tracing::warn!("skipping invalid plugin manifest: {msg}");
                    self.load_errors.push(msg);
                }
            }
        }
    }

    pub fn plugins(&self) -> &[InstalledPlugin] {
        &self.plugins
    }

    pub fn load_errors(&self) -> &[String] {
        &self.load_errors
    }

    pub fn get_plugin(&self, id: &str) -> Option<&InstalledPlugin> {
        self.plugins.iter().find(|p| p.manifest.id == id)
    }

    /// Resolves the enabled LSP plugin (if any) matching a file path's filename or extension.
    pub fn resolve_lsp_for_path(&self, path: &str) -> Option<ResolvedLspPlugin> {
        let filename = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let filename_lower = filename.to_ascii_lowercase();
        let ext_lower = filename
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase());

        for plugin in &self.plugins {
            if !plugin.enabled {
                continue;
            }
            let Some(lsp) = &plugin.manifest.lsp else {
                continue;
            };
            if lsp.command.trim().is_empty() {
                continue;
            }
            for lang in &plugin.manifest.languages {
                let name_hit = lang
                    .filenames
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case(&filename_lower));
                let ext_hit = ext_lower.as_deref().is_some_and(|ext| {
                    lang.extensions
                        .iter()
                        .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext))
                });
                if name_hit || ext_hit {
                    return Some(ResolvedLspPlugin {
                        plugin_id: plugin.manifest.id.clone(),
                        plugin_name: plugin.manifest.name.clone(),
                        language_id: lang.id.clone(),
                        command: lsp.full_command(),
                        unix_launch_command: lsp.unix_launch_command(),
                        initialization_options: lsp.initialization_options_json(),
                        trigger_characters: lsp.trigger_characters.clone(),
                        install_command: lsp.install_command.clone(),
                    });
                }
            }
        }
        None
    }

    /// Resolves the enabled plugin's declarative `[highlight]` rules (if any) matching `path`.
    /// When present, plugin highlighting takes priority over the IDE's built-in syntax layer.
    pub fn resolve_highlight_for_path(&self, path: &str) -> Option<ResolvedHighlightPlugin> {
        let filename = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let filename_lower = filename.to_ascii_lowercase();
        let ext_lower = filename
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase());

        for plugin in &self.plugins {
            if !plugin.enabled {
                continue;
            }
            let Some(hl) = &plugin.manifest.highlight else {
                continue;
            };
            if hl.is_empty() {
                continue;
            }
            for lang in &plugin.manifest.languages {
                let name_hit = lang
                    .filenames
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case(&filename_lower));
                let ext_hit = ext_lower.as_deref().is_some_and(|ext| {
                    lang.extensions
                        .iter()
                        .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext))
                });
                if name_hit || ext_hit {
                    return Some(ResolvedHighlightPlugin {
                        plugin_id: plugin.manifest.id.clone(),
                        plugin_name: plugin.manifest.name.clone(),
                        language_id: lang.id.clone(),
                        config: hl.clone(),
                    });
                }
            }
        }
        None
    }
}

pub fn load_manifest(path: &Path) -> Result<PluginManifest> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    let manifest: PluginManifest = toml::from_str(&raw)
        .with_context(|| format!("failed to parse TOML in {}", path.display()))?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

pub fn validate_manifest(manifest: &PluginManifest) -> Result<()> {
    let id = manifest.id.trim();
    if id.is_empty() {
        bail!("plugin `id` cannot be empty");
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        bail!("plugin `id` `{id}` may only contain ASCII alphanumeric, `-`, `_`, or `.`");
    }
    if manifest.name.trim().is_empty() {
        bail!("plugin `name` cannot be empty");
    }
    Ok(())
}

/// Writes a validated `plugin.toml` into `<plugins_dir>/<manifest.id>/plugin.toml`.
pub fn save_plugin_manifest(plugins_dir: &Path, manifest: &PluginManifest) -> Result<PathBuf> {
    validate_manifest(manifest)?;
    let plugin_dir = plugins_dir.join(manifest.id.trim());
    fs::create_dir_all(&plugin_dir)
        .with_context(|| format!("failed to create plugin directory {}", plugin_dir.display()))?;
    let path = plugin_dir.join("plugin.toml");
    let toml_text = toml::to_string_pretty(manifest).context("failed to serialize plugin.toml")?;
    fs::write(&path, toml_text)
        .with_context(|| format!("failed to write {}", path.display()))?;
    Ok(path)
}

/// Removes an installed plugin (either its `<id>/` directory or standalone `.toml` file).
pub fn remove_plugin_at(manifest_path: &Path) -> Result<()> {
    if manifest_path.file_name().and_then(|n| n.to_str()) == Some("plugin.toml")
        && let Some(parent) = manifest_path.parent()
    {
        fs::remove_dir_all(parent)
            .with_context(|| format!("failed to remove plugin directory {}", parent.display()))?;
    } else {
        fs::remove_file(manifest_path)
            .with_context(|| format!("failed to remove {}", manifest_path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_plugins_dir_never_resolves_any_lsp() {
        let tmp = std::env::temp_dir().join(format!("yare-plugin-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let reg = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        assert!(reg.plugins().is_empty());
        assert!(reg.resolve_lsp_for_path("/repo/src/main.rs").is_none());
        assert!(reg.resolve_lsp_for_path(r"C:\repo\app.py").is_none());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn installed_plugin_resolves_lsp_and_respects_disabled_state() {
        let tmp = std::env::temp_dir().join(format!("yare-plugin-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let manifest = PluginManifest {
            id: "rust-analyzer".to_string(),
            name: "Rust Analyzer".to_string(),
            version: "0.1.0".to_string(),
            description: "Rust LSP".to_string(),
            author: "community".to_string(),
            languages: vec![PluginLanguage {
                id: "rust".to_string(),
                extensions: vec!["rs".to_string()],
                filenames: vec![],
            }],
            lsp: Some(PluginLspConfig {
                command: "rust-analyzer".to_string(),
                args: vec![],
                fallback_commands: vec![],
                initialization_options: Some(toml::Value::Table({
                    let mut t = toml::map::Map::new();
                    t.insert("checkOnSave".to_string(), toml::Value::Boolean(true));
                    t
                })),
                trigger_characters: vec![".".to_string(), ":".to_string()],
                install_command: None,
                install_hint: None,
            }),
            highlight: Some(PluginHighlightConfig {
                line_comments: vec!["//".to_string()],
                keywords: vec!["fn".to_string(), "let".to_string()],
                ..Default::default()
            }),
        };
        let path = save_plugin_manifest(&tmp, &manifest).unwrap();
        assert!(path.is_file());

        let reg = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        let resolved = reg.resolve_lsp_for_path(r"C:\src\lib.rs").unwrap();
        assert_eq!(resolved.plugin_id, "rust-analyzer");
        assert_eq!(resolved.language_id, "rust");
        assert_eq!(resolved.command, "rust-analyzer");
        assert_eq!(resolved.initialization_options.unwrap()["checkOnSave"], true);
        assert!(reg.resolve_lsp_for_path("/repo/app.py").is_none());

        let hl = reg.resolve_highlight_for_path(r"C:\src\lib.rs").unwrap();
        assert_eq!(hl.plugin_id, "rust-analyzer");
        assert_eq!(hl.config.keywords, vec!["fn", "let"]);

        // Disabling the plugin stops both LSP and custom highlight resolution immediately
        let mut disabled = HashSet::new();
        disabled.insert("rust-analyzer".to_string());
        let reg_disabled = PluginRegistry::discover(Some(&tmp), &[], &disabled);
        assert!(reg_disabled.resolve_lsp_for_path("/repo/main.rs").is_none());
        assert!(reg_disabled.resolve_highlight_for_path("/repo/main.rs").is_none());

        remove_plugin_at(&path).unwrap();
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn official_catalog_and_example_manifests_validate_and_cover_core_languages() {
        let catalog = official_catalog();
        let ids: Vec<&str> = catalog.iter().map(|m| m.id.as_str()).collect();
        for required in [
            "rust-analyzer",
            "clangd",
            "gopls",
            "python-basedpyright",
            "markdown-marksman",
        ] {
            assert!(
                ids.contains(&required),
                "missing required catalog plugin `{required}`; got {ids:?}"
            );
        }

        let tmp = std::env::temp_dir().join(format!("yare-catalog-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        for manifest in &catalog {
            let p = save_plugin_manifest(&tmp, manifest).unwrap();
            let loaded = load_manifest(&p).unwrap();
            assert_eq!(loaded.id, manifest.id);
        }
        let reg = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        assert!(reg.resolve_lsp_for_path("/ws/main.rs").is_some());
        assert!(reg.resolve_lsp_for_path("/ws/main.cpp").is_some());
        assert!(reg.resolve_lsp_for_path("/ws/main.c").is_some());
        assert!(reg.resolve_lsp_for_path("/ws/main.go").is_some());
        assert!(reg.resolve_lsp_for_path("/ws/app.py").is_some());
        assert!(reg.resolve_lsp_for_path("/ws/README.md").is_some());

        let py = reg.resolve_lsp_for_path("/ws/app.py").unwrap();
        assert!(py.unix_launch_command.contains("basedpyright-langserver"));
        assert!(py.unix_launch_command.contains("pyright-langserver"));
        assert!(py.unix_launch_command.contains("pylsp"));

        // Verify every shipped example manifest under plugins/examples/ parses cleanly
        let examples_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("plugins")
            .join("examples");
        if examples_dir.is_dir() {
            let ex_reg = PluginRegistry::discover(Some(&examples_dir), &[], &HashSet::new());
            assert!(
                ex_reg.load_errors().is_empty(),
                "example plugin manifest errors: {:?}",
                ex_reg.load_errors()
            );
            assert!(ex_reg.resolve_lsp_for_path("/ws/README.md").is_some());
            assert!(ex_reg.resolve_lsp_for_path("/ws/main.go").is_some());
            assert!(ex_reg.resolve_lsp_for_path("/ws/main.rs").is_some());
            assert!(ex_reg.resolve_lsp_for_path("/ws/main.cpp").is_some());
            assert!(ex_reg.resolve_lsp_for_path("/ws/app.py").is_some());
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
