pub mod jsonc;
pub mod openvsx;
pub mod vsix;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use openvsx::{DEFAULT_OPENVSX_URL, OpenVsxExtension, OpenVsxSearchResponse, download_vsix, search_openvsx};
pub use vsix::{
    LoadedSnippet, LoadedVscodeTheme, VscodeTokenColor, install_vsix_bytes, install_vsix_file,
    load_language_configuration, load_vscode_snippets, load_vscode_theme, load_vsix_directory,
};

/// Language configuration loaded dynamically from a `.vsix` `language-configuration.json`.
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

/// TextMate / Sublime grammar contribution loaded from an external `.vsix` extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarContribution {
    pub language: Option<String>,
    pub scope_name: String,
    pub path: PathBuf,
}

/// Color theme contribution loaded from an external `.vsix` extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeContribution {
    pub id: String,
    pub label: String,
    pub ui_theme: String,
    pub path: PathBuf,
}

/// Code snippet file contribution loaded from an external `.vsix` extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetContribution {
    pub language: String,
    pub path: PathBuf,
}

/// External extension manifest loaded either from an unpacked VS Code `.vsix`
/// (`<plugins_dir>/<publisher.name>/package.json`) or an external `plugin.toml`.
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
    pub languages: Vec<PluginLanguage>,
    #[serde(default)]
    pub lsp: Option<PluginLspConfig>,
    #[serde(skip)]
    pub grammars: Vec<GrammarContribution>,
    #[serde(skip)]
    pub themes: Vec<ThemeContribution>,
    #[serde(skip)]
    pub snippets: Vec<SnippetContribution>,
}

fn default_version() -> String {
    "0.1.0".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginLanguage {
    /// Language identifier (e.g. from `.vsix` `contributes.languages[].id`).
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
    /// Optional fallback full commands declared by this external plugin.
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

    /// Builds a POSIX shell launcher that adds common user toolchain directories to `PATH` and
    /// tries `command` followed by any plugin-declared `fallback_commands`.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginFormat {
    /// Unpacked VS Code `.vsix` extension (`package.json`).
    Vsix,
    /// Standalone external TOML manifest (`plugin.toml`).
    Toml,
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

#[derive(Debug, Clone)]
pub struct RegisteredGrammar {
    pub plugin_id: String,
    pub language_id: Option<String>,
    pub scope_name: String,
    pub path: PathBuf,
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
    pub install_command: Option<String>,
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
            if path.is_dir() {
                // 1. Unpacked VS Code .vsix extension (`package.json` or `extension/package.json`)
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
                    continue;
                }

                // 2. External `plugin.toml` directory
                let toml_path = path.join("plugin.toml");
                if toml_path.is_file() {
                    self.try_load_toml(&toml_path, source, disabled_ids, seen_ids);
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("toml") {
                self.try_load_toml(&path, source, disabled_ids, seen_ids);
            }
        }
    }

    fn try_load_toml(
        &mut self,
        manifest_path: &Path,
        source: PluginSource,
        disabled_ids: &HashSet<String>,
        seen_ids: &mut HashSet<String>,
    ) {
        match load_manifest(manifest_path) {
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
                    format: PluginFormat::Toml,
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
    /// Returns `None` if no installed extension claims this file.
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

    /// Collects all TextMate / Sublime grammars contributed by enabled `.vsix` extensions.
    pub fn all_grammars(&self) -> Vec<RegisteredGrammar> {
        let mut out = Vec::new();
        for plugin in &self.plugins {
            if !plugin.enabled {
                continue;
            }
            for g in &plugin.manifest.grammars {
                let mut exts = Vec::new();
                let mut filenames = Vec::new();
                if let Some(lang_id) = &g.language {
                    for p in &self.plugins {
                        if !p.enabled {
                            continue;
                        }
                        for lang in &p.manifest.languages {
                            if lang.id.eq_ignore_ascii_case(lang_id) {
                                exts.extend(lang.extensions.iter().cloned());
                                filenames.extend(lang.filenames.iter().cloned());
                            }
                        }
                    }
                }
                out.push(RegisteredGrammar {
                    plugin_id: plugin.manifest.id.clone(),
                    language_id: g.language.clone(),
                    scope_name: g.scope_name.clone(),
                    path: g.path.clone(),
                    extensions: exts,
                    filenames,
                });
            }
        }
        out
    }

    /// Collects all color themes contributed by enabled `.vsix` extensions.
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

    /// Loads a specific theme by ID from installed & enabled `.vsix` extensions.
    pub fn load_theme(&self, theme_id: &str) -> Option<LoadedVscodeTheme> {
        let found = self
            .all_themes()
            .into_iter()
            .find(|t| t.id == theme_id || t.label.eq_ignore_ascii_case(theme_id))?;
        load_vscode_theme(&found.id, &found.label, &found.ui_theme, &found.path).ok()
    }

    /// Loads all snippets contributed for `language_id` across enabled `.vsix` extensions.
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

    /// Resolves the enabled LSP plugin (if any) matching a file path's filename or extension.
    pub fn resolve_lsp_for_path(&self, path: &str) -> Option<ResolvedLspPlugin> {
        let (filename_lower, ext_lower) = split_filename_ext(path);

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
}

fn split_filename_ext(path: &str) -> (String, Option<String>) {
    let filename = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let filename_lower = filename.to_ascii_lowercase();
    let ext_lower = filename
        .rsplit_once('.')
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

/// Removes an installed plugin/extension (its directory for unpacked `.vsix` or `plugin.toml` dirs).
pub fn remove_plugin_at(manifest_path: &Path) -> Result<()> {
    let fname = manifest_path.file_name().and_then(|n| n.to_str());
    if matches!(fname, Some("plugin.toml" | "package.json"))
        && let Some(parent) = manifest_path.parent()
    {
        // If unpacked inside `<ext>/extension/package.json`, remove `<ext>` too.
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
        assert!(reg.all_themes().is_empty());
        assert!(reg.resolve_language_for_path("/repo/src/main.rs").is_none());
        assert!(reg.resolve_lsp_for_path("/repo/src/main.rs").is_none());
        assert!(reg.snippets_for_language("rust").is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn installs_and_loads_real_vscode_vsix_with_theme_grammar_language_config_and_snippets() {
        let tmp = std::env::temp_dir().join(format!("yare-vsix-e2e-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // Build a synthetic standard VS Code `.vsix` archive in memory
        let mut zip_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut zip_buf);
            let opts = zip::write::SimpleFileOptions::default();

            zw.start_file("extension/package.json", opts).unwrap();
            zw.write_all(
                br#"{
                    // JSONC comment in package.json!
                    "publisher": "acme",
                    "name": "obscure-lang-pack",
                    "displayName": "%ext.name%",
                    "version": "1.2.3",
                    "description": "Theme + grammar + snippets for .zl files",
                    "contributes": {
                        "languages": [{
                            "id": "zlang",
                            "aliases": ["ZLang"],
                            "extensions": [".zl"],
                            "configuration": "./language-configuration.json"
                        }],
                        "grammars": [{
                            "language": "zlang",
                            "scopeName": "source.zlang",
                            "path": "./syntaxes/zlang.tmLanguage.json"
                        }],
                        "themes": [{
                            "label": "Acme Midnight",
                            "uiTheme": "vs-dark",
                            "path": "./themes/midnight.json"
                        }],
                        "snippets": [{
                            "language": "zlang",
                            "path": "./snippets/zlang.json"
                        }],
                    }
                }"#,
            )
            .unwrap();

            zw.start_file("extension/package.nls.json", opts).unwrap();
            zw.write_all(br#"{ "ext.name": "Acme ZLang Pack" }"#).unwrap();

            zw.start_file("extension/language-configuration.json", opts)
                .unwrap();
            zw.write_all(
                br#"{
                    "comments": { "lineComment": "//", "blockComment": ["/*", "*/"] },
                    "brackets": [["{", "}"], ["(", ")"]],
                    "autoClosingPairs": [{ "open": "{", "close": "}" }, ["\"", "\""]],
                }"#,
            )
            .unwrap();

            zw.start_file("extension/syntaxes/zlang.tmLanguage.json", opts)
                .unwrap();
            zw.write_all(
                br#"{
                    "name": "ZLang",
                    "scopeName": "source.zlang",
                    "patterns": [
                        { "match": "\\b(fn|let|return)\\b", "name": "keyword.control.zlang" },
                        { "match": "//.*$", "name": "comment.line.double-slash.zlang" }
                    ]
                }"#,
            )
            .unwrap();

            zw.start_file("extension/themes/midnight.json", opts).unwrap();
            zw.write_all(
                br##"{
                    "colors": {
                        "editor.background": "#10141C",
                        "editor.foreground": "#E6EDF3",
                    },
                    "tokenColors": [
                        { "scope": "keyword", "settings": { "foreground": "#FF7B72", "fontStyle": "bold" } },
                        { "scope": ["comment"], "settings": { "foreground": "#8B949E", "fontStyle": "italic" } },
                    ]
                }"##,
            )
            .unwrap();

            zw.start_file("extension/snippets/zlang.json", opts).unwrap();
            zw.write_all(
                br#"{
                    "Main Function": {
                        "prefix": ["main", "fnmain"],
                        "body": ["fn main() {", "    $0", "}"],
                        "description": "Entrypoint snippet"
                    }
                }"#,
            )
            .unwrap();

            zw.finish().unwrap();
        }

        let (manifest, pkg_path) = install_vsix_bytes(&tmp, zip_buf.get_ref()).unwrap();
        assert_eq!(manifest.id, "acme.obscure-lang-pack");
        assert_eq!(manifest.name, "Acme ZLang Pack");
        assert!(pkg_path.is_file());

        let reg = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        assert_eq!(reg.plugins().len(), 1);
        assert_eq!(reg.plugins()[0].format, PluginFormat::Vsix);

        // Dynamic language + language-configuration.json
        let lang = reg.resolve_language_for_path("/ws/demo.zl").unwrap();
        assert_eq!(lang.id, "zlang");
        assert_eq!(lang.display_name, "ZLang");
        let cfg = lang.configuration.unwrap();
        assert_eq!(cfg.line_comment.as_deref(), Some("//"));
        assert_eq!(cfg.brackets, vec![('{', '}'), ('(', ')')]);

        // Dynamic grammar
        let grammars = reg.all_grammars();
        assert_eq!(grammars.len(), 1);
        assert_eq!(grammars[0].scope_name, "source.zlang");
        assert_eq!(grammars[0].extensions, vec!["zl"]);

        // Dynamic theme
        let themes = reg.all_themes();
        assert_eq!(themes.len(), 1);
        let loaded_theme = reg.load_theme(&themes[0].id).unwrap();
        assert_eq!(
            loaded_theme.colors.get("editor.background").map(String::as_str),
            Some("#10141C")
        );
        assert_eq!(loaded_theme.token_colors.len(), 2);

        // Dynamic snippets
        let snips = reg.snippets_for_language("zlang");
        assert_eq!(snips.len(), 1);
        assert_eq!(snips[0].prefixes, vec!["main", "fnmain"]);
        assert!(snips[0].body.contains("fn main()"));

        // Attach external LSP config via companion `yare-lsp.toml`
        let ext_root = reg.plugins()[0].root_dir.clone();
        save_extension_lsp_config(
            &ext_root,
            Some(&PluginLspConfig {
                command: "zlang-lsp".to_string(),
                args: vec!["--stdio".to_string()],
                fallback_commands: vec![],
                initialization_options: None,
                trigger_characters: vec![".".to_string()],
                install_command: None,
                install_hint: None,
            }),
        )
        .unwrap();
        let reg2 = PluginRegistry::discover(Some(&tmp), &[], &HashSet::new());
        let lsp = reg2.resolve_lsp_for_path("/ws/demo.zl").unwrap();
        assert_eq!(lsp.command, "zlang-lsp --stdio");

        remove_plugin_at(&pkg_path).unwrap();
        assert!(!pkg_path.exists());
        let _ = fs::remove_dir_all(&tmp);
    }
}
