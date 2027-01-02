pub mod jsonc;
pub mod openvsx;
pub mod vsix;
pub mod yare_pkg;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use openvsx::{
    DEFAULT_OPENVSX_URL, OpenVsxExtension, OpenVsxExtensionDetails, OpenVsxSearchResponse,
    download_vsix, fetch_openvsx_details, search_openvsx,
};
pub use vsix::{
    LoadedSnippet, LoadedVscodeTheme, VscodeTokenColor, install_vsix_bytes, install_vsix_file,
    load_language_configuration, load_vscode_snippets, load_vscode_theme, load_vsix_directory,
};
pub use yare_pkg::{install_yare_bytes, install_yare_file, load_yare_manifest};

/// Syntax highlighting engine declared by an external grammar contribution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GrammarEngine {
    #[default]
    TextMate,
    SweetLine,
}

impl GrammarEngine {
    pub fn label(self) -> &'static str {
        match self {
            Self::TextMate => "TextMate",
            Self::SweetLine => "SweetLine",
        }
    }
}

/// Language configuration loaded dynamically from an external `language-configuration.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LanguageConfiguration {
    #[serde(default)]
    pub line_comment: Option<String>,
    #[serde(default)]
    pub block_comment: Option<(String, String)>,
    #[serde(default)]
    pub brackets: Vec<(char, char)>,
    #[serde(default)]
    pub auto_closing_pairs: Vec<(char, char)>,
}

/// Syntax grammar contribution loaded dynamically from an external `.vsix` or `.yare` plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarContribution {
    /// Stable globally unique grammar identifier (`{plugin_id}::{engine}::{syntax_key}`).
    pub id: String,
    pub engine: GrammarEngine,
    pub language: Option<String>,
    /// SweetLine JSON `"name"` or TextMate `"scopeName"`.
    pub syntax_key: String,
    pub path: PathBuf,
    /// For SweetLine grammars: compile inline `styles[]` into a dedicated palette.
    pub inline_style: bool,
    /// For SweetLine grammars: compile-time `#ifdef` macros for `importSyntax`.
    pub macros: Vec<String>,
    /// File extensions associated directly with this grammar (e.g. from SweetLine `fileSuffixes`).
    pub file_extensions: Vec<String>,
    /// Exact filenames associated directly with this grammar (e.g. from SweetLine `fileNames`).
    pub file_names: Vec<String>,
}

/// Color theme contribution loaded from an external `.vsix` or `.yare` plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeContribution {
    pub id: String,
    pub label: String,
    pub ui_theme: String,
    pub path: PathBuf,
}

/// Code snippet file contribution loaded from an external `.vsix` or `.yare` plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetContribution {
    pub language: String,
    pub path: PathBuf,
}

/// Declarative fold-display rule contributed by an external `.yare` plugin (`[[folding]]`).
///
/// Allows external language plugins to customize how collapsed regions render (for example,
/// turning a Java `import` block into `import …` instead of `import java.lang.String; …`)
/// without hardcoding any language rules into the yare kernel.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FoldDisplayRule {
    /// Optional language IDs this rule targets. When empty, applies to all languages declared
    /// by the contributing plugin.
    #[serde(default)]
    pub languages: Vec<String>,
    /// Optional LSP `FoldingRange.kind` filter (e.g. `"imports"`, `"comment"`, `"region"`).
    #[serde(default)]
    pub kind: Option<String>,
    /// Optional literal prefix matched after leading indentation on the fold's first line
    /// (e.g. `"import"`, `"use"`, `"/*"`). Keeps `[0, indent + prefix)` visible with syntax
    /// highlighting when `replace_line` is false.
    #[serde(default)]
    pub prefix: Option<String>,
    /// When true, hides the first line's non-indent text (`start_column = leading_indent`)
    /// so `collapsed_text` replaces the folded line body cleanly.
    #[serde(default)]
    pub replace_line: bool,
    /// Optional custom placeholder text rendered inside the fold pill when collapsed
    /// (e.g. `"..."`, `"import ..."`, `"… */"`). `None` uses the default ellipsis.
    #[serde(default)]
    pub collapsed_text: Option<String>,
}

impl FoldDisplayRule {
    /// Evaluates this rule against an optional LSP `kind` and the fold header's source line.
    /// Returns `Some((start_column_utf16, collapsed_text))` when matched.
    pub fn match_line(
        &self,
        kind: Option<&str>,
        start_line_text: &str,
    ) -> Option<(Option<u32>, Option<String>)> {
        if let Some(expected_kind) = self
            .kind
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let actual = kind.map(str::trim)?;
            if !actual.eq_ignore_ascii_case(expected_kind) {
                return None;
            }
        }

        let indent_bytes = start_line_text
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        let indent_utf16 = start_line_text[..indent_bytes].encode_utf16().count() as u32;
        let trimmed = &start_line_text[indent_bytes..];

        let start_column = if let Some(prefix) = self.prefix.as_deref().filter(|s| !s.is_empty()) {
            if !trimmed.starts_with(prefix) {
                return None;
            }
            if prefix
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                && trimmed[prefix.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return None;
            }
            if self.replace_line {
                Some(indent_utf16)
            } else {
                Some(indent_utf16 + prefix.encode_utf16().count() as u32)
            }
        } else if self.replace_line {
            Some(indent_utf16)
        } else {
            None
        };

        let collapsed_text = self
            .collapsed_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);

        if start_column.is_none() && collapsed_text.is_none() {
            return None;
        }
        Some((start_column, collapsed_text))
    }
}

/// External extension manifest loaded either from an unpacked VS Code `.vsix`
/// (`<plugins_dir>/<publisher.name>/package.json`) or a native `.yare` / `plugin.toml` extension.
///
/// The IDE kernel contains ZERO hardcoded extensions, themes, snippets, or language definitions.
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
    pub license: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub languages: Vec<PluginLanguage>,
    #[serde(default)]
    pub lsp: Option<PluginLspConfig>,
    #[serde(default)]
    pub folding: Vec<FoldDisplayRule>,
    #[serde(skip)]
    pub grammars: Vec<GrammarContribution>,
    #[serde(skip)]
    pub themes: Vec<ThemeContribution>,
    #[serde(skip)]
    pub snippets: Vec<SnippetContribution>,
    #[serde(skip)]
    pub readme_path: Option<PathBuf>,
    #[serde(skip)]
    pub changelog_path: Option<PathBuf>,
    #[serde(skip)]
    pub icon_path: Option<PathBuf>,
    /// Languages declared via VS Code `activationEvents` (`onLanguage:<id>`).
    #[serde(skip)]
    pub activation_languages: Vec<String>,
    /// Non-empty when a VS Code `.vsix` declares a JS Extension Host entrypoint (`main`/`browser`).
    #[serde(skip)]
    pub js_entrypoint: Option<String>,
    /// Approximate unpacked size on disk in bytes (0 for single-file manifests).
    #[serde(skip)]
    pub installed_size_bytes: u64,
}

fn default_version() -> String {
    "0.1.0".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginLanguage {
    /// Language identifier declared by the external extension.
    pub id: String,
    /// Optional human-friendly display aliases.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// File extensions without leading dot (case-insensitive).
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Exact filenames (case-insensitive).
    #[serde(default)]
    pub filenames: Vec<String>,
    /// Parsed `language-configuration.json` if provided by the extension.
    #[serde(skip)]
    pub configuration: Option<LanguageConfiguration>,
}

impl PluginLanguage {
    pub fn display_name(&self) -> &str {
        self.aliases
            .first()
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.id)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginLspConfig {
    /// Executable or command string used to start the language server over stdio.
    pub command: String,
    /// Optional arguments appended to `command`.
    #[serde(default)]
    pub args: Vec<String>,
    /// Optional explicit language IDs (e.g. `["rust"]`) when binding LSP to a language defined by
    /// another plugin or a VS Code `.vsix` without `contributes.languages`.
    #[serde(default)]
    pub languages: Vec<String>,
    /// Optional fallback full commands declared by this external plugin.
    #[serde(default)]
    pub fallback_commands: Vec<String>,
    /// Optional LSP `initialize.initializationOptions` table.
    #[serde(default)]
    pub initialization_options: Option<toml::Value>,
    /// Optional extra completion trigger characters.
    #[serde(default)]
    pub trigger_characters: Vec<String>,
    /// Optional priority-ordered workspace root marker filenames/directories declared by this
    /// plugin (e.g. `["Cargo.lock", "Cargo.toml", ".git"]`). Used when opening standalone files
    /// outside an explicitly opened workspace folder.
    #[serde(default)]
    pub root_markers: Vec<String>,
    /// Optional shell command the user can trigger from the Extensions panel to install the server.
    #[serde(default)]
    pub install_command: Option<String>,
    /// Short human-readable installation hint shown in the Extensions panel.
    #[serde(default)]
    pub install_hint: Option<String>,
}

impl PluginLspConfig {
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
    /// External plugins directory located next to the running application executable (`<exe_dir>/plugins`).
    AppDir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginFormat {
    /// Unpacked VS Code `.vsix` extension (`package.json`).
    Vsix,
    /// Native yare extension package (`.yare` / `plugin.toml`).
    Yare,
}

#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub manifest_path: PathBuf,
    pub root_dir: PathBuf,
    pub source: PluginSource,
    pub format: PluginFormat,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct ResolvedLanguage {
    pub id: String,
    pub display_name: String,
    pub plugin_id: String,
    pub configuration: Option<LanguageConfiguration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredGrammar {
    /// Stable globally unique ID (`{plugin_id}::{engine}::{syntax_key}`).
    pub id: String,
    pub plugin_id: String,
    pub plugin_name: String,
    pub engine: GrammarEngine,
    pub language_id: Option<String>,
    /// SweetLine JSON `"name"` or TextMate `"scopeName"`.
    pub syntax_key: String,
    pub path: PathBuf,
    pub inline_style: bool,
    pub macros: Vec<String>,
    pub extensions: Vec<String>,
    pub filenames: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RegisteredTheme {
    pub id: String,
    pub label: String,
    pub ui_theme: String,
    pub path: PathBuf,
    pub plugin_id: String,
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
    pub root_markers: Vec<String>,
    pub install_command: Option<String>,
}

/// Searches ancestor directories of `file_path` for the highest-priority plugin-declared workspace
/// root marker (checking each marker in `markers` in order of precedence, up to 32 ancestor levels).
///
/// The yare kernel contains zero hardcoded language root markers; markers come strictly from
/// installed external `.yare` / `.vsix` plugins.
pub fn find_local_workspace_root(file_path: &Path, markers: &[String]) -> Option<PathBuf> {
    if markers.is_empty() {
        return None;
    }
    let start_dir = if file_path.is_dir() {
        file_path
    } else {
        file_path.parent()?
    };
    let ancestors: Vec<&Path> = start_dir.ancestors().take(32).collect();
    for raw_marker in markers {
        let marker = raw_marker.trim();
        if marker.is_empty() {
            continue;
        }
        for dir in &ancestors {
            if dir.join(marker).exists() {
                return Some((*dir).to_path_buf());
            }
        }
    }
    None
}

/// Installs a local `.yare` or `.vsix` package archive into `plugins_dir`.
pub fn install_extension_file(
    plugins_dir: &Path,
    package_path: &Path,
) -> Result<(PluginManifest, PathBuf)> {
    let ext = package_path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("yare") => install_yare_file(plugins_dir, package_path),
        Some("vsix") => install_vsix_file(plugins_dir, package_path),
        _ => bail!(
            "unsupported extension package `{}` (expected `.yare` or `.vsix`)",
            package_path.display()
        ),
    }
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

    /// Returns `<executable_dir>/plugins` if an external plugins directory exists alongside the
    /// running binary (standard external distribution directory; zero built-in data in kernel).
    pub fn app_plugins_dir() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?.join("plugins");
        dir.is_dir().then_some(dir)
    }

    /// Scans user plugins dir (and any optional workspace plugin dirs) without any built-in defaults.
    pub fn discover(
        user_dir: Option<&Path>,
        workspace_dirs: &[PathBuf],
        disabled_ids: &HashSet<String>,
    ) -> Self {
        Self::discover_all(user_dir, workspace_dirs, None, disabled_ids)
    }

    /// Scans workspace, user, and optional app-adjacent external plugin directories in priority order.
    /// Workspace and user extensions always override app-directory packages with the same ID.
    pub fn discover_all(
        user_dir: Option<&Path>,
        workspace_dirs: &[PathBuf],
        app_dir: Option<&Path>,
        disabled_ids: &HashSet<String>,
    ) -> Self {
        let mut reg = Self::default();
        let mut seen_ids = HashSet::new();

        for dir in workspace_dirs {
            reg.scan_dir(dir, PluginSource::WorkspaceDir, disabled_ids, &mut seen_ids);
        }
        if let Some(dir) = user_dir {
            reg.scan_dir(dir, PluginSource::UserDir, disabled_ids, &mut seen_ids);
        }
        if let Some(dir) = app_dir {
            reg.scan_dir(dir, PluginSource::AppDir, disabled_ids, &mut seen_ids);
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
            if path.is_dir() {
                // 1. Native yare extension directory (`plugin.toml`)
                let toml_path = path.join("plugin.toml");
                if toml_path.is_file() {
                    self.try_load_yare(&toml_path, source, disabled_ids, seen_ids);
                    continue;
                }

                // 2. Unpacked VS Code .vsix extension (`package.json` or `extension/package.json`)
                if path.join("package.json").is_file()
                    || path.join("extension").join("package.json").is_file()
                {
                    match load_vsix_directory(&path) {
                        Ok((manifest, pkg_path)) => {
                            if !seen_ids.insert(manifest.id.clone()) {
                                continue;
                            }
                            let enabled = !disabled_ids.contains(&manifest.id);
                            let root_dir = pkg_path.parent().unwrap_or(&path).to_path_buf();
                            self.plugins.push(InstalledPlugin {
                                manifest,
                                manifest_path: pkg_path,
                                root_dir,
                                source,
                                format: PluginFormat::Vsix,
                                enabled,
                            });
                        }
                        Err(err) => {
                            let msg = format!("{}: {err:#}", path.display());
                            tracing::warn!("skipping invalid VSIX extension: {msg}");
                            self.load_errors.push(msg);
                        }
                    }
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("toml") {
                self.try_load_yare(&path, source, disabled_ids, seen_ids);
            }
        }
    }

    fn try_load_yare(
        &mut self,
        manifest_path: &Path,
        source: PluginSource,
        disabled_ids: &HashSet<String>,
        seen_ids: &mut HashSet<String>,
    ) {
        match load_yare_manifest(manifest_path) {
            Ok(manifest) => {
                if !seen_ids.insert(manifest.id.clone()) {
                    return;
                }
                let enabled = !disabled_ids.contains(&manifest.id);
                let root_dir = manifest_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .to_path_buf();
                self.plugins.push(InstalledPlugin {
                    manifest,
                    manifest_path: manifest_path.to_path_buf(),
                    root_dir,
                    source,
                    format: PluginFormat::Yare,
                    enabled,
                });
            }
            Err(err) => {
                let msg = format!("{}: {err:#}", manifest_path.display());
                tracing::warn!("skipping invalid yare plugin manifest: {msg}");
                self.load_errors.push(msg);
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

    /// Dynamically resolves a file's language definition strictly from installed & enabled plugins.
    pub fn resolve_language_for_path(&self, path: &str) -> Option<ResolvedLanguage> {
        let (filename_lower, ext_lower) = split_filename_ext(path);
        for plugin in &self.plugins {
            if !plugin.enabled {
                continue;
            }
            for lang in &plugin.manifest.languages {
                if language_matches(lang, &filename_lower, ext_lower.as_deref()) {
                    return Some(ResolvedLanguage {
                        id: lang.id.clone(),
                        display_name: lang.display_name().to_string(),
                        plugin_id: plugin.manifest.id.clone(),
                        configuration: lang.configuration.clone(),
                    });
                }
            }
        }
        None
    }

    /// Collects all grammars (SweetLine & TextMate) contributed by enabled `.vsix` & `.yare` plugins.
    pub fn all_grammars(&self) -> Vec<RegisteredGrammar> {
        let mut out = Vec::new();
        for plugin in &self.plugins {
            if !plugin.enabled {
                continue;
            }
            for g in &plugin.manifest.grammars {
                let mut exts = g.file_extensions.clone();
                let mut filenames = g.file_names.clone();
                if let Some(lang_id) = &g.language {
                    // Prefer language associations declared by this same plugin first; fall back to
                    // other enabled plugins only if this plugin did not declare extensions for it.
                    let mut own_found = false;
                    for lang in &plugin.manifest.languages {
                        if lang.id.eq_ignore_ascii_case(lang_id) {
                            own_found = true;
                            push_unique_ci(&mut exts, &lang.extensions);
                            push_unique_ci(&mut filenames, &lang.filenames);
                        }
                    }
                    if !own_found && exts.is_empty() && filenames.is_empty() {
                        for other in &self.plugins {
                            if !other.enabled {
                                continue;
                            }
                            for lang in &other.manifest.languages {
                                if lang.id.eq_ignore_ascii_case(lang_id) {
                                    push_unique_ci(&mut exts, &lang.extensions);
                                    push_unique_ci(&mut filenames, &lang.filenames);
                                }
                            }
                        }
                    }
                }
                out.push(RegisteredGrammar {
                    id: g.id.clone(),
                    plugin_id: plugin.manifest.id.clone(),
                    plugin_name: plugin.manifest.name.clone(),
                    engine: g.engine,
                    language_id: g.language.clone(),
                    syntax_key: g.syntax_key.clone(),
                    path: g.path.clone(),
                    inline_style: g.inline_style,
                    macros: g.macros.clone(),
                    extensions: exts,
                    filenames,
                });
            }
        }
        out
    }

    /// Returns EVERY enabled syntax grammar (across all `.vsix` and `.yare` plugins, both SweetLine
    /// and TextMate) that claims `path`. When 2+ items are returned, the UI lets the user explicitly
    /// choose which highlight plugin to activate for this file type.
    pub fn matching_grammars_for_path(&self, path: &str) -> Vec<RegisteredGrammar> {
        let (filename_lower, ext_lower) = split_filename_ext(path);
        let mut seen = HashSet::new();
        let mut matches: Vec<RegisteredGrammar> = self
            .all_grammars()
            .into_iter()
            .filter(|g| {
                let name_hit = g
                    .filenames
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case(&filename_lower));
                let ext_hit = ext_lower.as_deref().is_some_and(|ext| {
                    g.extensions
                        .iter()
                        .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext))
                });
                (name_hit || ext_hit) && seen.insert(g.id.clone())
            })
            .collect();

        matches.sort_by(|a, b| {
            a.plugin_name
                .to_lowercase()
                .cmp(&b.plugin_name.to_lowercase())
                .then_with(|| a.engine.label().cmp(b.engine.label()))
                .then_with(|| a.syntax_key.cmp(&b.syntax_key))
        });
        matches
    }

    /// Stable preference key for persisting per-file-type highlighter selections (`ext:<ext>` or `file:<name>`).
    pub fn file_grammar_preference_key(&self, path: &str) -> String {
        let (filename_lower, ext_lower) = split_filename_ext(path);
        if let Some(ext) = ext_lower.filter(|e| !e.is_empty()) {
            format!("ext:{ext}")
        } else {
            format!("file:{filename_lower}")
        }
    }

    /// Collects all color themes contributed by enabled `.vsix` & `.yare` plugins.
    pub fn all_themes(&self) -> Vec<RegisteredTheme> {
        let mut out = Vec::new();
        for plugin in &self.plugins {
            if !plugin.enabled {
                continue;
            }
            for t in &plugin.manifest.themes {
                out.push(RegisteredTheme {
                    id: t.id.clone(),
                    label: t.label.clone(),
                    ui_theme: t.ui_theme.clone(),
                    path: t.path.clone(),
                    plugin_id: plugin.manifest.id.clone(),
                });
            }
        }
        out
    }

    /// Loads a specific theme by ID from installed & enabled plugins.
    pub fn load_theme(&self, theme_id: &str) -> Option<LoadedVscodeTheme> {
        let found = self
            .all_themes()
            .into_iter()
            .find(|t| t.id == theme_id || t.label.eq_ignore_ascii_case(theme_id))?;
        load_vscode_theme(&found.id, &found.label, &found.ui_theme, &found.path).ok()
    }

    /// Loads all snippets contributed for `language_id` across enabled plugins.
    pub fn snippets_for_language(&self, language_id: &str) -> Vec<LoadedSnippet> {
        let mut out = Vec::new();
        for plugin in &self.plugins {
            if !plugin.enabled {
                continue;
            }
            for s in &plugin.manifest.snippets {
                if s.language.eq_ignore_ascii_case(language_id)
                    && let Ok(loaded) = load_vscode_snippets(&s.path)
                {
                    out.extend(loaded);
                }
            }
        }
        out
    }

    /// Returns all declarative fold-display rules contributed by enabled external plugins
    /// targeting `language_id`.
    pub fn folding_rules_for_language(&self, language_id: &str) -> Vec<FoldDisplayRule> {
        let mut out = Vec::new();
        for plugin in &self.plugins {
            if !plugin.enabled || plugin.manifest.folding.is_empty() {
                continue;
            }
            let plugin_targets_lang = plugin
                .manifest
                .languages
                .iter()
                .any(|l| l.id.eq_ignore_ascii_case(language_id))
                || plugin.manifest.lsp.as_ref().is_some_and(|l| {
                    l.languages
                        .iter()
                        .any(|id| id.eq_ignore_ascii_case(language_id))
                })
                || plugin.manifest.grammars.iter().any(|g| {
                    g.language
                        .as_deref()
                        .is_some_and(|id| id.eq_ignore_ascii_case(language_id))
                });

            for rule in &plugin.manifest.folding {
                let matches_lang = if rule.languages.is_empty() {
                    plugin_targets_lang
                } else {
                    rule.languages
                        .iter()
                        .any(|id| id.eq_ignore_ascii_case(language_id))
                };
                if matches_lang {
                    out.push(rule.clone());
                }
            }
        }
        out
    }

    /// Resolves the enabled LSP plugin (if any) matching a file path's filename, extension,
    /// or cross-plugin language ID (including VS Code `.vsix` `onLanguage:<id>` activation events
    /// and companion `yare-lsp.toml` language bindings).
    pub fn resolve_lsp_for_path(&self, path: &str) -> Option<ResolvedLspPlugin> {
        let (filename_lower, ext_lower) = split_filename_ext(path);

        // Pass 1: direct match against this plugin's own `[[languages]]`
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
                if language_matches(lang, &filename_lower, ext_lower.as_deref()) {
                    return Some(build_resolved_lsp(plugin, lsp, &lang.id));
                }
            }
        }

        // Pass 2: cross-plugin match by resolved language ID (e.g. `rust-lang.rust-analyzer`
        // declaring `activationEvents: ["onLanguage:rust"]` + companion `yare-lsp.toml` while
        // `yare.sweetline-rust` or `vscode.rust` supplies the `.rs` -> `rust` mapping).
        if let Some(resolved_lang) = self.resolve_language_for_path(path) {
            let lang_id = resolved_lang.id.as_str();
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
                let matches_lang = lsp
                    .languages
                    .iter()
                    .any(|l| l.eq_ignore_ascii_case(lang_id))
                    || plugin
                        .manifest
                        .activation_languages
                        .iter()
                        .any(|l| l.eq_ignore_ascii_case(lang_id))
                    || plugin
                        .manifest
                        .languages
                        .iter()
                        .any(|l| l.id.eq_ignore_ascii_case(lang_id));
                if matches_lang {
                    return Some(build_resolved_lsp(plugin, lsp, lang_id));
                }
            }
        }

        None
    }
}

fn build_resolved_lsp(
    plugin: &InstalledPlugin,
    lsp: &PluginLspConfig,
    lang_id: &str,
) -> ResolvedLspPlugin {
    ResolvedLspPlugin {
        plugin_id: plugin.manifest.id.clone(),
        plugin_name: plugin.manifest.name.clone(),
        language_id: lang_id.to_string(),
        command: lsp.full_command(),
        unix_launch_command: lsp.unix_launch_command(),
        initialization_options: lsp.initialization_options_json(),
        trigger_characters: lsp.trigger_characters.clone(),
        root_markers: lsp.root_markers.clone(),
        install_command: lsp.install_command.clone(),
    }
}

pub(crate) fn find_doc_file(root: &Path, candidates: &[&str]) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && let Some(name) = p.file_name().and_then(|n| n.to_str())
        {
            files.push((name.to_string(), p));
        }
    }
    for wanted in candidates {
        if let Some((_, path)) = files
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
        {
            return Some(path.clone());
        }
    }
    None
}

pub(crate) fn dir_size_bytes(root: &Path) -> u64 {
    fn walk(dir: &Path, depth: usize, total: &mut u64) {
        if depth > 6 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                *total = total.saturating_add(meta.len());
            } else if meta.is_dir() {
                walk(&entry.path(), depth + 1, total);
            }
        }
    }
    let mut total = 0u64;
    walk(root, 0, &mut total);
    total
}

fn push_unique_ci(dst: &mut Vec<String>, src: &[String]) {
    for item in src {
        if !dst.iter().any(|existing| existing.eq_ignore_ascii_case(item)) {
            dst.push(item.clone());
        }
    }
}

fn split_filename_ext(path: &str) -> (String, Option<String>) {
    let filename = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let filename_lower = filename.to_ascii_lowercase();
    let ext_lower = filename
        .rsplit_once('.')
        .filter(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
        .map(|(_, ext)| ext.to_ascii_lowercase());
    (filename_lower, ext_lower)
}

fn language_matches(
    lang: &PluginLanguage,
    filename_lower: &str,
    ext_lower: Option<&str>,
) -> bool {
    let name_hit = lang
        .filenames
        .iter()
        .any(|f| f.eq_ignore_ascii_case(filename_lower));
    let ext_hit = ext_lower.is_some_and(|ext| {
        lang.extensions
            .iter()
            .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext))
    });
    name_hit || ext_hit
}

pub fn load_manifest(path: &Path) -> Result<PluginManifest> {
    load_yare_manifest(path)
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

/// Writes a validated external `plugin.toml` into `<plugins_dir>/<manifest.id>/plugin.toml`.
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

/// Saves or removes an external `yare-lsp.toml` companion config inside an unpacked `.vsix` directory.
pub fn save_extension_lsp_config(
    ext_root: &Path,
    lsp: Option<&PluginLspConfig>,
) -> Result<PathBuf> {
    let path = ext_root.join("yare-lsp.toml");
    match lsp {
        Some(cfg) if !cfg.command.trim().is_empty() => {
            let text = toml::to_string_pretty(cfg).context("failed to serialize yare-lsp.toml")?;
            fs::write(&path, text)
                .with_context(|| format!("failed to write {}", path.display()))?;
        }
        _ => {
            if path.is_file() {
                fs::remove_file(&path)?;
            }
        }
    }
    Ok(path)
}

/// Removes an installed plugin/extension (its directory for unpacked `.vsix` or `.yare` dirs).
pub fn remove_plugin_at(manifest_path: &Path) -> Result<()> {
    let fname = manifest_path.file_name().and_then(|n| n.to_str());
    if matches!(fname, Some("plugin.toml" | "package.json"))
        && let Some(parent) = manifest_path.parent()
    {
        let remove_target = if parent.file_name().and_then(|n| n.to_str()) == Some("extension") {
            parent.parent().unwrap_or(parent)
        } else {
            parent
        };
        fs::remove_dir_all(remove_target).with_context(|| {
            format!(
                "failed to remove plugin directory {}",
                remove_target.display()
            )
        })?;
    } else {
        fs::remove_file(manifest_path)
            .with_context(|| format!("failed to remove {}", manifest_path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn empty_plugins_dir_contains_zero_builtin_extensions_languages_themes_or_snippets() {
        let tmp = std::env::temp_dir().join(format!("yare-plugin-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let reg = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        assert!(reg.plugins().is_empty());
        assert!(reg.all_grammars().is_empty());
        assert!(reg.matching_grammars_for_path("/repo/src/main.rs").is_empty());
        assert!(reg.all_themes().is_empty());
        assert!(reg.resolve_language_for_path("/repo/src/main.rs").is_none());
        assert!(reg.resolve_lsp_for_path("/repo/src/main.rs").is_none());
        assert!(reg.snippets_for_language("rust").is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn installs_yare_package_and_detects_multi_plugin_conflicts_across_vsix_and_sweetline() {
        let tmp =
            std::env::temp_dir().join(format!("yare-multi-conflict-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // 1. Install a native `.yare` package containing a SweetLine grammar + theme + snippets
        let mut yare_zip = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut yare_zip);
            let opts = zip::write::SimpleFileOptions::default();

            zw.start_file("plugin.toml", opts).unwrap();
            zw.write_all(
                br#"
id = "yare.demo-sweetline"
name = "DemoLang (SweetLine)"
version = "1.0.0"

[[grammars]]
engine = "sweetline"
path = "./syntaxes/demo.json"

[[themes]]
label = "Yare Night"
ui_theme = "vs-dark"
path = "./themes/night.json"

[[snippets]]
language = "demolang"
path = "./snippets/demo.json"
"#,
            )
            .unwrap();

            zw.start_file("syntaxes/demo.json", opts).unwrap();
            zw.write_all(
                br##"{
                    "name": "demolang",
                    "fileSuffixes": [".dl"],
                    "states": {
                        "default": [
                            { "pattern": "\\b(fn|let)\\b", "style": "keyword" }
                        ]
                    }
                }"##,
            )
            .unwrap();

            zw.start_file("themes/night.json", opts).unwrap();
            zw.write_all(
                br##"{
                    "colors": { "editor.background": "#121318" },
                    "tokenColors": [
                        { "scope": "keyword", "settings": { "foreground": "#FF5555" } }
                    ]
                }"##,
            )
            .unwrap();

            zw.start_file("snippets/demo.json", opts).unwrap();
            zw.write_all(
                br#"{
                    "Fn": { "prefix": "fn", "body": ["fn ${1:name}() {}"] }
                }"#,
            )
            .unwrap();

            zw.finish().unwrap();
        }
        let (yare_manifest, _) = install_yare_bytes(&tmp, yare_zip.get_ref()).unwrap();
        assert_eq!(yare_manifest.id, "yare.demo-sweetline");
        assert_eq!(yare_manifest.grammars.len(), 1);
        assert_eq!(yare_manifest.grammars[0].engine, GrammarEngine::SweetLine);
        assert_eq!(yare_manifest.grammars[0].syntax_key, "demolang");

        // 2. Install TWO competing VS Code `.vsix` plugins ALSO claiming `.dl` (same scopeName!)
        for (publisher, display) in [("vendor-a", "Vendor A Demo"), ("vendor-b", "Vendor B Demo")] {
            let mut vsix_zip = std::io::Cursor::new(Vec::new());
            {
                let mut zw = zip::ZipWriter::new(&mut vsix_zip);
                let opts = zip::write::SimpleFileOptions::default();
                zw.start_file("extension/package.json", opts).unwrap();
                zw.write_all(
                    format!(
                        r#"{{
                            "publisher": "{publisher}",
                            "name": "demo-tm",
                            "displayName": "{display}",
                            "version": "1.0.0",
                            "contributes": {{
                                "languages": [{{ "id": "demolang", "extensions": [".dl"] }}],
                                "grammars": [{{ "language": "demolang", "scopeName": "source.demo", "path": "./demo.tmLanguage.json" }}]
                            }}
                        }}"#
                    )
                    .as_bytes(),
                )
                .unwrap();
                zw.start_file("extension/demo.tmLanguage.json", opts).unwrap();
                zw.write_all(
                    br#"{
                        "name": "Demo",
                        "scopeName": "source.demo",
                        "patterns": [{ "match": "\\b(fn|let)\\b", "name": "keyword.control.demo" }]
                    }"#,
                )
                .unwrap();
                zw.finish().unwrap();
            }
            install_vsix_bytes(&tmp, vsix_zip.get_ref()).unwrap();
        }

        let reg = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        assert_eq!(reg.plugins().len(), 3);

        // ALL THREE plugins (1 SweetLine .yare + 2 TextMate .vsix) match `/ws/a.dl` with distinct IDs!
        let matches = reg.matching_grammars_for_path("/ws/a.dl");
        assert_eq!(
            matches.len(),
            3,
            "expected all 3 conflicting highlighters (1 SweetLine + 2 TextMate), got {matches:?}"
        );
        assert!(matches.iter().any(|m| m.engine == GrammarEngine::SweetLine));
        assert_eq!(
            matches
                .iter()
                .filter(|m| m.engine == GrammarEngine::TextMate)
                .count(),
            2
        );
        assert_eq!(reg.file_grammar_preference_key("/ws/a.dl"), "ext:dl");
        assert_eq!(
            reg.file_grammar_preference_key("/ws/Dockerfile"),
            "file:dockerfile"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn vsix_activation_language_and_companion_lsp_resolves_across_plugins_with_readme() {
        use std::io::Write;

        let tmp = std::env::temp_dir().join(format!(
            "yare-vsix-lsp-detail-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // 1. Native `.yare` plugin defining `rust` language (`.rs`) + README.md
        let mut yare_zip = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut yare_zip);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("plugin.toml", opts).unwrap();
            zw.write_all(
                br#"
id = "yare.demo-rust-lang"
name = "Rust Lang (.yare)"
version = "1.0.0"
license = "MIT"
categories = ["Programming Languages"]
repository = "https://example.com/yare"

[[languages]]
id = "rust"
extensions = ["rs"]
"#,
            )
            .unwrap();
            zw.start_file("README.md", opts).unwrap();
            zw.write_all(b"# Rust Lang\n\nNative yare plugin.\n").unwrap();
            zw.finish().unwrap();
        }
        let (yare_m, _) = install_yare_bytes(&tmp, yare_zip.get_ref()).unwrap();
        assert!(yare_m.readme_path.as_deref().is_some_and(Path::is_file));
        assert_eq!(yare_m.license.as_deref(), Some("MIT"));
        assert!(yare_m.installed_size_bytes > 0);

        // 2. VS Code `.vsix` mirroring `rust-lang.rust-analyzer`: JS entrypoint +
        //    `activationEvents: ["onLanguage:rust"]` + README.md, with ZERO `contributes.languages`!
        let mut vsix_zip = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut vsix_zip);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("extension/package.json", opts).unwrap();
            zw.write_all(
                br#"{
                    "publisher": "rust-lang",
                    "name": "rust-analyzer",
                    "displayName": "rust-analyzer",
                    "version": "0.3.3170",
                    "description": "Rust language support for Visual Studio Code",
                    "license": "MIT OR Apache-2.0",
                    "main": "./out/main.js",
                    "categories": ["Programming Languages", "Formatters"],
                    "repository": { "type": "git", "url": "https://github.com/rust-lang/rust-analyzer" },
                    "activationEvents": ["onLanguage:rust"],
                    "contributes": {}
                }"#,
            )
            .unwrap();
            zw.start_file("extension/README.md", opts).unwrap();
            zw.write_all(b"# rust-analyzer\n\nFast Rust IDE support.\n").unwrap();
            zw.finish().unwrap();
        }
        let (vsix_m, vsix_pkg_path) = install_vsix_bytes(&tmp, vsix_zip.get_ref()).unwrap();
        assert_eq!(vsix_m.js_entrypoint.as_deref(), Some("./out/main.js"));
        assert_eq!(vsix_m.activation_languages, vec!["rust".to_string()]);
        assert!(vsix_m.readme_path.as_deref().is_some_and(Path::is_file));
        assert_eq!(
            vsix_m.repository.as_deref(),
            Some("https://github.com/rust-lang/rust-analyzer")
        );

        // Before binding `yare-lsp.toml`, no LSP spawns (zero built-in probing)
        let reg_before = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        assert!(reg_before.resolve_lsp_for_path("/cloud/src/main.rs").is_none());

        // After saving companion `yare-lsp.toml` on the `.vsix`, `resolve_lsp_for_path` resolves
        // `rust-analyzer` via cross-plugin `onLanguage:rust` + `yare.demo-rust-lang`'s `.rs` mapping!
        let vsix_root = vsix_pkg_path.parent().unwrap();
        save_extension_lsp_config(
            vsix_root,
            Some(&PluginLspConfig {
                command: "rust-analyzer".into(),
                args: Vec::new(),
                languages: Vec::new(),
                fallback_commands: Vec::new(),
                initialization_options: None,
                trigger_characters: vec![".".into(), ":".into()],
                root_markers: vec!["Cargo.lock".into(), "Cargo.toml".into()],
                install_command: Some("rustup component add rust-analyzer".into()),
                install_hint: None,
            }),
        )
        .unwrap();

        let reg_after = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        let resolved = reg_after
            .resolve_lsp_for_path("/cloud/src/main.rs")
            .expect("expected cross-plugin LSP resolution for .rs");
        assert_eq!(resolved.plugin_id, "rust-lang.rust-analyzer");
        assert_eq!(resolved.language_id, "rust");
        assert_eq!(resolved.command, "rust-analyzer");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn loads_and_matches_external_yare_folding_display_rules() {
        let tmp = std::env::temp_dir().join(format!("yare-fold-rule-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mut yare_zip = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut yare_zip);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("plugin.toml", opts).unwrap();
            zw.write_all(
                r#"
id = "yare.demo-java"
name = "Java Demo"
version = "1.0.0"

[[languages]]
id = "java"
extensions = ["java"]

[[folding]]
kind = "imports"
prefix = "import"

[[folding]]
kind = "comment"
prefix = "/*"
collapsed_text = "… */"
"#
                .as_bytes(),
            )
            .unwrap();
            zw.finish().unwrap();
        }
        install_yare_bytes(&tmp, yare_zip.get_ref()).unwrap();

        let reg = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        let rules = reg.folding_rules_for_language("java");
        assert_eq!(rules.len(), 2);

        // Matches Java import line, preserving `"import"` (cols 0..6) with word-boundary safety
        assert_eq!(
            rules[0].match_line(Some("imports"), "import java.lang.String;"),
            Some((Some(6), None))
        );
        assert_eq!(
            rules[0].match_line(Some("imports"), "  import java.util.List;"),
            Some((Some(8), None))
        );
        assert_eq!(
            rules[0].match_line(Some("imports"), "important_helper();"),
            None
        );
        assert_eq!(
            rules[0].match_line(Some("region"), "import java.lang.String;"),
            None
        );

        // Matches indented block comment with custom collapsed text
        assert_eq!(
            rules[1].match_line(Some("comment"), "    /* Copyright 2026"),
            Some((Some(6), Some("… */".to_string())))
        );

        // Replace-line mode sets start_column to leading indent so collapsed_text replaces the line
        let replace_rule = FoldDisplayRule {
            languages: vec!["java".into()],
            kind: Some("imports".into()),
            prefix: Some("import".into()),
            replace_line: true,
            collapsed_text: Some("import ...".into()),
        };
        assert_eq!(
            replace_rule.match_line(Some("imports"), "  import java.lang.String;"),
            Some((Some(2), Some("import ...".to_string())))
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn find_local_workspace_root_respects_plugin_marker_priority() {
        let tmp = std::env::temp_dir().join(format!("yare-root-marker-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let sub_src = tmp.join("crates").join("app").join("src");
        fs::create_dir_all(&sub_src).unwrap();
        fs::write(tmp.join("Cargo.lock"), "").unwrap();
        fs::write(tmp.join("Cargo.toml"), "[workspace]\n").unwrap();
        fs::write(tmp.join("crates").join("app").join("Cargo.toml"), "[package]\n").unwrap();
        let main_rs = sub_src.join("main.rs");
        fs::write(&main_rs, "fn main() {}\n").unwrap();

        // Priority-ordered markers find the Cargo workspace root via `Cargo.lock`
        let ws_root = find_local_workspace_root(
            &main_rs,
            &["Cargo.lock".into(), "Cargo.toml".into()],
        );
        assert_eq!(ws_root.as_deref(), Some(tmp.as_path()));

        // Without `Cargo.lock` in priority list, falls back to nearest `Cargo.toml`
        let crate_root = find_local_workspace_root(&main_rs, &["Cargo.toml".into()]);
        assert_eq!(
            crate_root.as_deref(),
            Some(tmp.join("crates").join("app").as_path())
        );

        // Empty plugin markers never fall back to hardcoded filenames
        assert_eq!(find_local_workspace_root(&main_rs, &[]), None);

        let _ = fs::remove_dir_all(&tmp);
    }
}
