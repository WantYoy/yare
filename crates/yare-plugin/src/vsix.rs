use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;

use crate::jsonc::parse_jsonc;
use crate::{
    GrammarContribution, GrammarEngine, LanguageConfiguration, LanguageFoldingConfig,
    PluginLanguage, PluginLspConfig, PluginManifest, SnippetContribution, ThemeContribution,
    dir_size_bytes, find_doc_file,
};

/// A VS Code color theme loaded dynamically from an installed `.vsix` extension.
#[derive(Debug, Clone, Default)]
pub struct LoadedVscodeTheme {
    pub id: String,
    pub label: String,
    /// `"vs-dark"`, `"vs"`, or `"hc-black"`
    pub ui_theme: String,
    /// Standard VS Code workbench/editor colors (e.g. `"editor.background" -> "#282c34"`).
    pub colors: HashMap<String, String>,
    /// Standard TextMate `tokenColors` rules from the `.vsix` theme JSON.
    pub token_colors: Vec<VscodeTokenColor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VscodeTokenColor {
    pub scopes: Vec<String>,
    pub foreground: Option<String>,
    pub background: Option<String>,
    pub font_style: Option<String>,
}

/// A VS Code code snippet loaded dynamically from an installed `.vsix` extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSnippet {
    pub name: String,
    pub prefixes: Vec<String>,
    pub body: String,
    pub description: Option<String>,
}

/// Unpacks a `.vsix` file on disk into `<plugins_dir>/<publisher.name>/` and validates its manifest.
pub fn install_vsix_file(plugins_dir: &Path, vsix_path: &Path) -> Result<(PluginManifest, PathBuf)> {
    let bytes = fs::read(vsix_path)
        .with_context(|| format!("failed to read VSIX `{}`", vsix_path.display()))?;
    install_vsix_bytes(plugins_dir, &bytes)
}

/// Unpacks raw `.vsix` ZIP bytes into `<plugins_dir>/<publisher.name>/` with zip-slip protection.
pub fn install_vsix_bytes(plugins_dir: &Path, bytes: &[u8]) -> Result<(PluginManifest, PathBuf)> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).context("invalid .vsix archive (not a ZIP)")?;

    // 1. Locate & parse `extension/package.json` (or root `package.json`) before extracting
    let (pkg_prefix, pkg_raw) = read_package_json_from_zip(&mut archive)?;
    let nls_raw = read_optional_zip_string(&mut archive, &format!("{pkg_prefix}package.nls.json"));
    let pkg_json = parse_jsonc(&pkg_raw).context("invalid extension/package.json in .vsix")?;
    let nls_map = nls_raw
        .as_deref()
        .and_then(|s| parse_jsonc(s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    let id = extract_vsix_id(&pkg_json)?;
    let target_root = plugins_dir.join(&id);
    if target_root.exists() {
        fs::remove_dir_all(&target_root).with_context(|| {
            format!(
                "failed to replace existing extension directory {}",
                target_root.display()
            )
        })?;
    }
    fs::create_dir_all(&target_root).with_context(|| {
        format!(
            "failed to create extension directory {}",
            target_root.display()
        )
    })?;

    // 2. Extract files under `extension/` (or archive root) safely
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let raw_name = entry.name().replace('\\', "/");
        let rel_str = if !pkg_prefix.is_empty() {
            match raw_name.strip_prefix(&pkg_prefix) {
                Some(r) => r,
                None => continue,
            }
        } else {
            raw_name.as_str()
        };
        if rel_str.is_empty() {
            continue;
        }
        let Some(safe_rel) = sanitize_zip_rel_path(rel_str) else {
            continue;
        };
        let dest_path = target_root.join(safe_rel);
        if entry.is_dir() {
            fs::create_dir_all(&dest_path)?;
        } else {
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = fs::File::create(&dest_path)?;
            std::io::copy(&mut entry, &mut out)?;
        }
    }

    let pkg_path = target_root.join("package.json");
    let manifest = parse_vsix_manifest_from_dir(&target_root, &pkg_json, &nls_map)?;
    Ok((manifest, pkg_path))
}

/// Loads an unpacked VS Code extension directory (`<ext_dir>/package.json` or `<ext_dir>/extension/package.json`).
pub fn load_vsix_directory(ext_dir: &Path) -> Result<(PluginManifest, PathBuf)> {
    let (root, pkg_path) = if ext_dir.join("package.json").is_file() {
        (ext_dir.to_path_buf(), ext_dir.join("package.json"))
    } else if ext_dir.join("extension").join("package.json").is_file() {
        let r = ext_dir.join("extension");
        let p = r.join("package.json");
        (r, p)
    } else {
        bail!("no package.json found in {}", ext_dir.display());
    };

    let raw = fs::read_to_string(&pkg_path)
        .with_context(|| format!("failed to read {}", pkg_path.display()))?;
    let pkg_json = parse_jsonc(&raw)
        .with_context(|| format!("failed to parse {}", pkg_path.display()))?;

    let nls_map = fs::read_to_string(root.join("package.nls.json"))
        .ok()
        .and_then(|s| parse_jsonc(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    let manifest = parse_vsix_manifest_from_dir(&root, &pkg_json, &nls_map)?;
    Ok((manifest, pkg_path))
}

/// Resolves a VS Code Color Theme JSON file (recursively merging `"include"` parent themes).
pub fn load_vscode_theme(
    id: &str,
    label: &str,
    ui_theme: &str,
    path: &Path,
) -> Result<LoadedVscodeTheme> {
    let mut visited = HashSet::new();
    let mut colors = HashMap::new();
    let mut token_colors = Vec::new();
    load_theme_recursive(path, &mut visited, &mut colors, &mut token_colors)?;

    Ok(LoadedVscodeTheme {
        id: id.to_string(),
        label: label.to_string(),
        ui_theme: ui_theme.to_string(),
        colors,
        token_colors,
    })
}

fn load_theme_recursive(
    path: &Path,
    visited: &mut HashSet<PathBuf>,
    colors: &mut HashMap<String, String>,
    token_colors: &mut Vec<VscodeTokenColor>,
) -> Result<()> {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canon) {
        return Ok(());
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read theme file {}", path.display()))?;
    let json =
        parse_jsonc(&raw).with_context(|| format!("failed to parse theme {}", path.display()))?;

    // Inherit base theme first if `include` is specified
    if let Some(inc) = json.get("include").and_then(Value::as_str)
        && let Some(parent_dir) = path.parent()
    {
        let inc_path = parent_dir.join(inc);
        if inc_path.is_file() {
            let _ = load_theme_recursive(&inc_path, visited, colors, token_colors);
        }
    }

    if let Some(obj) = json.get("colors").and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(hex) = v.as_str() {
                colors.insert(k.clone(), hex.to_string());
            }
        }
    }

    if let Some(arr) = json.get("tokenColors").and_then(Value::as_array) {
        for item in arr {
            let Some(settings) = item.get("settings").and_then(Value::as_object) else {
                continue;
            };
            let foreground = settings
                .get("foreground")
                .and_then(Value::as_str)
                .map(String::from);
            let background = settings
                .get("background")
                .and_then(Value::as_str)
                .map(String::from);
            let font_style = settings
                .get("fontStyle")
                .and_then(Value::as_str)
                .map(String::from);

            let scopes = match item.get("scope") {
                Some(Value::String(s)) => s
                    .split(',')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>(),
                Some(Value::Array(list)) => list
                    .iter()
                    .filter_map(Value::as_str)
                    .flat_map(|s| s.split(','))
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>(),
                _ => Vec::new(),
            };

            if scopes.is_empty() {
                // Global fallback foreground/background inside `tokenColors`
                if let Some(fg) = foreground {
                    colors.entry("editor.foreground".to_string()).or_insert(fg);
                }
                if let Some(bg) = background {
                    colors.entry("editor.background".to_string()).or_insert(bg);
                }
            } else if foreground.is_some() || background.is_some() || font_style.is_some() {
                token_colors.push(VscodeTokenColor {
                    scopes,
                    foreground,
                    background,
                    font_style,
                });
            }
        }
    }

    Ok(())
}

/// Parses a VS Code JSONC snippets file (`contributes.snippets[].path`).
pub fn load_vscode_snippets(path: &Path) -> Result<Vec<LoadedSnippet>> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read snippets file {}", path.display()))?;
    let json =
        parse_jsonc(&raw).with_context(|| format!("failed to parse snippets {}", path.display()))?;
    let Some(map) = json.as_object() else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    for (name, val) in map {
        let prefixes = match val.get("prefix") {
            Some(Value::String(s)) if !s.trim().is_empty() => vec![s.clone()],
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(String::from)
                .collect(),
            _ => continue,
        };
        if prefixes.is_empty() {
            continue;
        }
        let body = match val.get("body") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        let description = match val.get("description") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Array(arr)) => Some(
                arr.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ => None,
        };
        out.push(LoadedSnippet {
            name: name.clone(),
            prefixes,
            body,
            description,
        });
    }
    Ok(out)
}

/// Loads a VS Code `language-configuration.json` file (brackets, auto-closing pairs, comments).
pub fn load_language_configuration(path: &Path) -> Option<LanguageConfiguration> {
    let raw = fs::read_to_string(path).ok()?;
    let json = parse_jsonc(&raw).ok()?;

    let mut cfg = LanguageConfiguration::default();

    if let Some(comments) = json.get("comments").and_then(Value::as_object) {
        cfg.line_comment = comments
            .get("lineComment")
            .and_then(Value::as_str)
            .map(String::from);
        if let Some(arr) = comments.get("blockComment").and_then(Value::as_array)
            && arr.len() >= 2
            && let (Some(o), Some(c)) = (arr[0].as_str(), arr[1].as_str())
        {
            cfg.block_comment = Some((o.to_string(), c.to_string()));
        }
    }

    if let Some(brackets) = json.get("brackets").and_then(Value::as_array) {
        for pair in brackets {
            if let Some(arr) = pair.as_array()
                && arr.len() >= 2
                && let (Some(o), Some(c)) = (arr[0].as_str(), arr[1].as_str())
                && let (Some(oc), Some(cc)) = (single_char(o), single_char(c))
            {
                cfg.brackets.push((oc, cc));
            }
        }
    }

    if let Some(pairs) = json.get("autoClosingPairs").and_then(Value::as_array) {
        for item in pairs {
            let pair = if let Some(arr) = item.as_array()
                && arr.len() >= 2
            {
                Some((arr[0].as_str(), arr[1].as_str()))
            } else {
                item.as_object().map(|obj| {
                    (
                        obj.get("open").and_then(Value::as_str),
                        obj.get("close").and_then(Value::as_str),
                    )
                })
            };
            if let Some((Some(o), Some(c))) = pair
                && let (Some(oc), Some(cc)) = (single_char(o), single_char(c))
            {
                cfg.auto_closing_pairs.push((oc, cc));
            }
        }
    }

    if let Some(folding_obj) = json.get("folding").and_then(Value::as_object) {
        let off_side = folding_obj
            .get("offSide")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let markers = folding_obj.get("markers").and_then(Value::as_object);
        let start_marker = markers
            .and_then(|m| m.get("start"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let end_marker = markers
            .and_then(|m| m.get("end"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        if off_side || (start_marker.is_some() && end_marker.is_some()) {
            cfg.folding = Some(LanguageFoldingConfig {
                off_side,
                start_marker,
                end_marker,
            });
        }
    }

    Some(cfg)
}

fn single_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    let c = chars.next()?;
    if chars.next().is_none() {
        Some(c)
    } else {
        None
    }
}

fn parse_vsix_manifest_from_dir(
    root: &Path,
    pkg: &Value,
    nls: &serde_json::Map<String, Value>,
) -> Result<PluginManifest> {
    let id = extract_vsix_id(pkg)?;
    let raw_name = pkg
        .get("displayName")
        .and_then(Value::as_str)
        .or_else(|| pkg.get("name").and_then(Value::as_str))
        .unwrap_or(&id);
    let name = resolve_nls(raw_name, nls);
    let version = pkg
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("0.1.0")
        .to_string();
    let description = pkg
        .get("description")
        .and_then(Value::as_str)
        .map(|s| resolve_nls(s, nls))
        .unwrap_or_default();
    let author = pkg
        .get("publisher")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let license = pkg
        .get("license")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let repository = pkg.get("repository").and_then(|v| {
        v.as_str()
            .or_else(|| v.get("url").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.strip_prefix("git+").unwrap_or(s).to_string())
    });
    let homepage = pkg
        .get("homepage")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let categories = pkg
        .get("categories")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| resolve_nls(s, nls))
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let keywords = pkg
        .get("keywords")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let icon_path = pkg
        .get("icon")
        .and_then(Value::as_str)
        .and_then(|rel| resolve_ext_asset(root, rel));
    let js_entrypoint = pkg
        .get("main")
        .or_else(|| pkg.get("browser"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let mut activation_languages = Vec::new();
    if let Some(arr) = pkg.get("activationEvents").and_then(Value::as_array) {
        for ev in arr {
            if let Some(s) = ev.as_str()
                && let Some(lang) = s.trim().strip_prefix("onLanguage:")
            {
                let clean = lang.trim();
                if !clean.is_empty()
                    && !activation_languages
                        .iter()
                        .any(|x: &String| x.eq_ignore_ascii_case(clean))
                {
                    activation_languages.push(clean.to_string());
                }
            }
        }
    }
    let readme_path = find_doc_file(root, &["README.md", "readme.md", "README.txt", "README"]);
    let changelog_path = find_doc_file(root, &["CHANGELOG.md", "changelog.md", "HISTORY.md"]);
    let installed_size_bytes = dir_size_bytes(root);

    let mut languages = Vec::new();
    let mut grammars = Vec::new();
    let mut themes = Vec::new();
    let mut snippets = Vec::new();
    let mut lsp: Option<PluginLspConfig> = None;

    if let Some(contributes) = pkg.get("contributes").and_then(Value::as_object) {
        if let Some(arr) = contributes.get("languages").and_then(Value::as_array) {
            for lang in arr {
                let Some(lang_id) = lang.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let aliases = lang
                    .get("aliases")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(|s| resolve_nls(s, nls))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let extensions = lang
                    .get("extensions")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(|s| s.trim().trim_start_matches('.').to_string())
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let filenames = lang
                    .get("filenames")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(String::from)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let configuration = lang
                    .get("configuration")
                    .and_then(Value::as_str)
                    .and_then(|rel| resolve_ext_asset(root, rel))
                    .and_then(|p| load_language_configuration(&p));

                languages.push(PluginLanguage {
                    id: lang_id.to_string(),
                    aliases,
                    extensions,
                    filenames,
                    configuration,
                });
            }
        }

        if let Some(arr) = contributes.get("grammars").and_then(Value::as_array) {
            for g in arr {
                let Some(scope_name) = g.get("scopeName").and_then(Value::as_str) else {
                    continue;
                };
                let Some(rel_path) = g.get("path").and_then(Value::as_str) else {
                    continue;
                };
                let Some(path) = resolve_ext_asset(root, rel_path) else {
                    continue;
                };
                let language = g.get("language").and_then(Value::as_str).map(String::from);
                let grammar_id = format!("{id}::textmate::{scope_name}");
                grammars.push(GrammarContribution {
                    id: grammar_id,
                    engine: GrammarEngine::TextMate,
                    language,
                    syntax_key: scope_name.to_string(),
                    path,
                    inline_style: false,
                    macros: Vec::new(),
                    file_extensions: Vec::new(),
                    file_names: Vec::new(),
                });
            }
        }

        if let Some(arr) = contributes.get("themes").and_then(Value::as_array) {
            for t in arr {
                let Some(rel_path) = t.get("path").and_then(Value::as_str) else {
                    continue;
                };
                let Some(path) = resolve_ext_asset(root, rel_path) else {
                    continue;
                };
                let raw_label = t
                    .get("label")
                    .or_else(|| t.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("Unnamed Theme");
                let label = resolve_nls(raw_label, nls);
                let ui_theme = t
                    .get("uiTheme")
                    .and_then(Value::as_str)
                    .unwrap_or("vs-dark")
                    .to_string();
                let theme_id = format!("{id}::{label}");
                themes.push(ThemeContribution {
                    id: theme_id,
                    label,
                    ui_theme,
                    path,
                });
            }
        }

        if let Some(arr) = contributes.get("snippets").and_then(Value::as_array) {
            for s in arr {
                let Some(language) = s.get("language").and_then(Value::as_str) else {
                    continue;
                };
                let Some(rel_path) = s.get("path").and_then(Value::as_str) else {
                    continue;
                };
                let Some(path) = resolve_ext_asset(root, rel_path) else {
                    continue;
                };
                snippets.push(SnippetContribution {
                    language: language.to_string(),
                    path,
                });
            }
        }

        // Optional external `contributes.yareLsp` inside custom `.vsix` package.json
        if let Some(yare_lsp) = contributes.get("yareLsp")
            && let Ok(parsed) = serde_json::from_value::<PluginLspConfig>(yare_lsp.clone())
        {
            lsp = Some(parsed);
        }
    }

    // Companion external `yare-lsp.toml` saved alongside an unpacked `.vsix` takes precedence
    let companion_lsp = root.join("yare-lsp.toml");
    if companion_lsp.is_file()
        && let Ok(raw) = fs::read_to_string(&companion_lsp)
        && let Ok(parsed) = toml::from_str::<PluginLspConfig>(&raw)
    {
        lsp = Some(parsed);
    }

    Ok(PluginManifest {
        id,
        name,
        version,
        description,
        author,
        license,
        repository,
        homepage,
        categories,
        keywords,
        languages,
        lsp,
        folding: Vec::new(),
        tasks: Vec::new(),
        grammars,
        themes,
        snippets,
        readme_path,
        changelog_path,
        icon_path,
        activation_languages,
        js_entrypoint,
        installed_size_bytes,
    })
}

fn extract_vsix_id(pkg: &Value) -> Result<String> {
    let name = pkg
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("package.json missing `name`"))?;
    let publisher = pkg
        .get("publisher")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let raw = match publisher {
        Some(pub_name) => format!("{pub_name}.{name}"),
        None => name.to_string(),
    };
    let clean: String = raw
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    if clean.is_empty() || clean.starts_with('.') {
        bail!("invalid extension identifier derived from `{raw}`");
    }
    Ok(clean)
}

fn resolve_nls(value: &str, nls: &serde_json::Map<String, Value>) -> String {
    let trimmed = value.trim();
    if trimmed.len() >= 3
        && trimmed.starts_with('%')
        && trimmed.ends_with('%')
        && let Some(localized) = nls.get(&trimmed[1..trimmed.len() - 1]).and_then(Value::as_str)
    {
        return localized.to_string();
    }
    value.to_string()
}

fn resolve_ext_asset(root: &Path, rel: &str) -> Option<PathBuf> {
    let clean = rel.trim().replace('\\', "/");
    let stripped = clean.trim_start_matches("./").trim_start_matches('/');
    let safe = sanitize_zip_rel_path(stripped)?;
    let full = root.join(safe);
    if full.is_file() { Some(full) } else { None }
}

fn sanitize_zip_rel_path(raw: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn read_package_json_from_zip<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<(String, String)> {
    for prefix in ["extension/", ""] {
        let candidate = format!("{prefix}package.json");
        if let Some(content) = read_optional_zip_string(archive, &candidate) {
            return Ok((prefix.to_string(), content));
        }
    }
    bail!("not a valid VS Code .vsix archive: missing `extension/package.json`")
}

fn read_optional_zip_string<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> Option<String> {
    let mut file = archive.by_name(name).ok()?;
    let mut buf = String::new();
    file.read_to_string(&mut buf).ok()?;
    Some(buf)
}
