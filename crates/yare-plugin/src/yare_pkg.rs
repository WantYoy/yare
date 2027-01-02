use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;

use crate::jsonc::parse_jsonc;
use crate::vsix::load_language_configuration;
use crate::{
    FoldRule, GrammarContribution, GrammarEngine, PluginLanguage, PluginLspConfig, PluginManifest,
    PluginTask, SnippetContribution, ThemeContribution, dir_size_bytes, find_doc_file,
    validate_manifest,
};

/// Unpacks a native `.yare` extension package (ZIP archive containing `plugin.toml` + assets)
/// into `<plugins_dir>/<manifest.id>/` with zip-slip protection.
pub fn install_yare_file(plugins_dir: &Path, yare_path: &Path) -> Result<(PluginManifest, PathBuf)> {
    let bytes = fs::read(yare_path)
        .with_context(|| format!("failed to read .yare package `{}`", yare_path.display()))?;
    install_yare_bytes(plugins_dir, &bytes)
}

/// Unpacks raw `.yare` ZIP bytes into `<plugins_dir>/<manifest.id>/` and validates `plugin.toml`.
pub fn install_yare_bytes(plugins_dir: &Path, bytes: &[u8]) -> Result<(PluginManifest, PathBuf)> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).context("invalid .yare package (not a ZIP)")?;

    let (prefix, raw_toml) = read_plugin_toml_from_zip(&mut archive)?;
    let raw_manifest: RawYareManifest =
        toml::from_str(&raw_toml).context("invalid plugin.toml inside .yare package")?;
    let id = raw_manifest.id.trim().to_string();
    validate_id_and_name(&id, &raw_manifest.name)?;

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

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let raw_name = entry.name().replace('\\', "/");
        let rel_str = if !prefix.is_empty() {
            match raw_name.strip_prefix(&prefix) {
                Some(r) => r,
                None => continue,
            }
        } else {
            raw_name.as_str()
        };
        if rel_str.is_empty() {
            continue;
        }
        let Some(safe_rel) = sanitize_rel_path(rel_str) else {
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

    let manifest_path = target_root.join("plugin.toml");
    let manifest = load_yare_manifest(&manifest_path)?;
    Ok((manifest, manifest_path))
}

/// Loads a native yare `plugin.toml` manifest and resolves all relative asset paths
/// (SweetLine/TextMate grammars, themes, snippets, `language-configuration.json`).
pub fn load_yare_manifest(manifest_path: &Path) -> Result<PluginManifest> {
    let raw = fs::read_to_string(manifest_path)
        .with_context(|| format!("failed to read {}", manifest_path.display()))?;
    let parsed: RawYareManifest = toml::from_str(&raw)
        .with_context(|| format!("failed to parse TOML in {}", manifest_path.display()))?;
    let root = manifest_path.parent().unwrap_or_else(|| Path::new("."));

    let mut languages: Vec<PluginLanguage> = parsed
        .languages
        .into_iter()
        .map(|l| {
            let configuration = l
                .configuration
                .as_deref()
                .and_then(|rel| resolve_asset(root, rel))
                .and_then(|p| load_language_configuration(&p));
            let extensions = l
                .extensions
                .into_iter()
                .map(|e| e.trim().trim_start_matches('.').to_string())
                .filter(|e| !e.is_empty())
                .collect();
            PluginLanguage {
                id: l.id,
                aliases: l.aliases,
                extensions,
                filenames: l.filenames,
                configuration,
            }
        })
        .collect();

    let mut grammars = Vec::new();
    for g in parsed.grammars {
        let Some(asset_path) = resolve_asset(root, &g.path) else {
            tracing::warn!(
                "yare plugin `{}` grammar asset missing: {}",
                parsed.id,
                g.path
            );
            continue;
        };

        let mut syntax_key = g
            .name
            .or(g.scope_name)
            .unwrap_or_default()
            .trim()
            .to_string();
        let mut file_extensions: Vec<String> = g
            .extensions
            .into_iter()
            .map(|e| e.trim().trim_start_matches('.').to_string())
            .filter(|e| !e.is_empty())
            .collect();
        let mut file_names = g.filenames;

        // Auto-extract SweetLine JSON metadata (`name`, `fileSuffixes`, `fileNames`) so plugin
        // authors don't have to duplicate metadata in `plugin.toml`.
        if g.engine == GrammarEngine::SweetLine
            && let Some(meta) = peek_sweetline_json_meta(&asset_path)
        {
            if syntax_key.is_empty() && !meta.name.is_empty() {
                syntax_key = meta.name;
            }
            for ext in meta.extensions {
                if !file_extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)) {
                    file_extensions.push(ext);
                }
            }
            for fname in meta.filenames {
                if !file_names.iter().any(|f| f.eq_ignore_ascii_case(&fname)) {
                    file_names.push(fname);
                }
            }
        }

        if syntax_key.is_empty() {
            syntax_key = asset_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("syntax")
                .to_string();
        }

        let language = g.language.or_else(|| {
            if g.engine == GrammarEngine::SweetLine {
                Some(syntax_key.clone())
            } else {
                None
            }
        });

        // If the SweetLine JSON declared extensions/filenames and no `[[languages]]` entry
        // matches yet, synthesize a language entry dynamically from the external file metadata.
        if let Some(lang_id) = &language
            && (!file_extensions.is_empty() || !file_names.is_empty())
            && !languages
                .iter()
                .any(|l| l.id.eq_ignore_ascii_case(lang_id))
        {
            languages.push(PluginLanguage {
                id: lang_id.clone(),
                aliases: vec![syntax_key.clone()],
                extensions: file_extensions.clone(),
                filenames: file_names.clone(),
                configuration: None,
            });
        }

        let engine_tag = match g.engine {
            GrammarEngine::SweetLine => "sweetline",
            GrammarEngine::TextMate => "textmate",
        };
        let grammar_id = format!("{}::{}::{}", parsed.id.trim(), engine_tag, syntax_key);
        grammars.push(GrammarContribution {
            id: grammar_id,
            engine: g.engine,
            language,
            syntax_key,
            path: asset_path,
            inline_style: g.inline_style,
            macros: g.macros,
            file_extensions,
            file_names,
        });
    }

    let mut themes = Vec::new();
    for t in parsed.themes {
        let Some(asset_path) = resolve_asset(root, &t.path) else {
            continue;
        };
        let label = if t.label.trim().is_empty() {
            asset_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Theme")
                .to_string()
        } else {
            t.label
        };
        let ui_theme = if t.ui_theme.trim().is_empty() {
            "vs-dark".to_string()
        } else {
            t.ui_theme
        };
        let theme_id = format!("{}::{}", parsed.id.trim(), label);
        themes.push(ThemeContribution {
            id: theme_id,
            label,
            ui_theme,
            path: asset_path,
        });
    }

    let mut snippets = Vec::new();
    for s in parsed.snippets {
        let Some(asset_path) = resolve_asset(root, &s.path) else {
            continue;
        };
        if !s.language.trim().is_empty() {
            snippets.push(SnippetContribution {
                language: s.language,
                path: asset_path,
            });
        }
    }

    let readme_path = parsed
        .readme
        .as_deref()
        .and_then(|rel| resolve_asset(root, rel))
        .or_else(|| find_doc_file(root, &["README.md", "readme.md", "README.txt", "README"]));
    let changelog_path = parsed
        .changelog
        .as_deref()
        .and_then(|rel| resolve_asset(root, rel))
        .or_else(|| find_doc_file(root, &["CHANGELOG.md", "changelog.md"]));
    let icon_path = parsed
        .icon
        .as_deref()
        .and_then(|rel| resolve_asset(root, rel));

    // Allow a companion `yare-lsp.toml` saved next to `plugin.toml` to bind or override LSP
    // settings from the UI without modifying the original `plugin.toml`.
    let mut lsp = parsed.lsp;
    let companion_lsp = root.join("yare-lsp.toml");
    if companion_lsp.is_file()
        && let Ok(raw_lsp) = fs::read_to_string(&companion_lsp)
        && let Ok(parsed_lsp) = toml::from_str::<PluginLspConfig>(&raw_lsp)
    {
        lsp = Some(parsed_lsp);
    }

    let is_dir_plugin = manifest_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("plugin.toml"));
    let installed_size_bytes = if is_dir_plugin {
        dir_size_bytes(root)
    } else {
        fs::metadata(manifest_path).map(|m| m.len()).unwrap_or(0)
    };

    let manifest = PluginManifest {
        id: parsed.id,
        name: parsed.name,
        version: parsed.version,
        description: parsed.description,
        author: parsed.author,
        license: parsed.license,
        repository: parsed.repository,
        homepage: parsed.homepage,
        categories: parsed.categories,
        keywords: parsed.keywords,
        languages,
        lsp,
        folding: parsed.folding,
        tasks: parsed.tasks,
        grammars,
        themes,
        snippets,
        readme_path,
        changelog_path,
        icon_path,
        activation_languages: Vec::new(),
        js_entrypoint: None,
        installed_size_bytes,
    };
    validate_manifest(&manifest)?;
    Ok(manifest)
}

#[derive(Deserialize)]
struct RawYareManifest {
    id: String,
    name: String,
    #[serde(default = "default_version")]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    repository: Option<String>,
    #[serde(default)]
    homepage: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    readme: Option<String>,
    #[serde(default)]
    changelog: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    languages: Vec<RawYareLanguage>,
    #[serde(default)]
    grammars: Vec<RawYareGrammar>,
    #[serde(default)]
    themes: Vec<RawYareTheme>,
    #[serde(default)]
    snippets: Vec<RawYareSnippet>,
    #[serde(default)]
    lsp: Option<PluginLspConfig>,
    #[serde(default)]
    folding: Vec<FoldRule>,
    #[serde(default)]
    tasks: Vec<PluginTask>,
}

fn default_version() -> String {
    "0.1.0".to_string()
}

#[derive(Deserialize)]
struct RawYareLanguage {
    id: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    extensions: Vec<String>,
    #[serde(default)]
    filenames: Vec<String>,
    #[serde(default)]
    configuration: Option<String>,
}

#[derive(Deserialize)]
struct RawYareGrammar {
    #[serde(default = "default_sweetline_engine")]
    engine: GrammarEngine,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    scope_name: Option<String>,
    path: String,
    #[serde(default)]
    inline_style: bool,
    #[serde(default)]
    macros: Vec<String>,
    #[serde(default)]
    extensions: Vec<String>,
    #[serde(default)]
    filenames: Vec<String>,
}

fn default_sweetline_engine() -> GrammarEngine {
    GrammarEngine::SweetLine
}

#[derive(Deserialize)]
struct RawYareTheme {
    #[serde(default)]
    label: String,
    #[serde(default)]
    ui_theme: String,
    path: String,
}

#[derive(Deserialize)]
struct RawYareSnippet {
    language: String,
    path: String,
}

struct SweetLineJsonMeta {
    name: String,
    extensions: Vec<String>,
    filenames: Vec<String>,
}

fn peek_sweetline_json_meta(path: &Path) -> Option<SweetLineJsonMeta> {
    let raw = fs::read_to_string(path).ok()?;
    let json = parse_jsonc(&raw).ok()?;
    let name = json
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();

    let mut extensions = Vec::new();
    if let Some(arr) = json.get("fileSuffixes").and_then(Value::as_array) {
        for v in arr {
            if let Some(s) = v.as_str() {
                let clean = s.trim().trim_start_matches('.').to_string();
                if !clean.is_empty() {
                    extensions.push(clean);
                }
            }
        }
    }
    if let Some(s) = json.get("fileSuffix").and_then(Value::as_str) {
        let clean = s.trim().trim_start_matches('.').to_string();
        if !clean.is_empty() {
            extensions.push(clean);
        }
    }

    let mut filenames = Vec::new();
    if let Some(arr) = json.get("fileNames").and_then(Value::as_array) {
        for v in arr {
            if let Some(s) = v.as_str()
                && !s.trim().is_empty()
            {
                filenames.push(s.trim().to_string());
            }
        }
    }
    if let Some(s) = json.get("fileName").and_then(Value::as_str)
        && !s.trim().is_empty()
    {
        filenames.push(s.trim().to_string());
    }

    Some(SweetLineJsonMeta {
        name,
        extensions,
        filenames,
    })
}

fn validate_id_and_name(id: &str, name: &str) -> Result<()> {
    if id.is_empty() {
        bail!("plugin `id` cannot be empty");
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        bail!("plugin `id` `{id}` may only contain ASCII alphanumeric, `-`, `_`, or `.`");
    }
    if name.trim().is_empty() {
        bail!("plugin `name` cannot be empty");
    }
    Ok(())
}

fn resolve_asset(root: &Path, rel: &str) -> Option<PathBuf> {
    let clean = rel.trim().replace('\\', "/");
    let stripped = clean.trim_start_matches("./").trim_start_matches('/');
    let safe = sanitize_rel_path(stripped)?;
    let full = root.join(safe);
    if full.is_file() { Some(full) } else { None }
}

fn sanitize_rel_path(raw: &str) -> Option<PathBuf> {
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

fn read_plugin_toml_from_zip<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<(String, String)> {
    // 1. Direct root `plugin.toml`
    if let Some(content) = read_zip_string(archive, "plugin.toml") {
        return Ok((String::new(), content));
    }
    // 2. Single wrapper directory `<dir>/plugin.toml`
    let mut found_prefix: Option<String> = None;
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let name = entry.name().replace('\\', "/");
        if let Some(prefix) = name.strip_suffix("plugin.toml")
            && prefix.matches('/').count() == 1
        {
            found_prefix = Some(prefix.to_string());
            break;
        }
    }
    if let Some(prefix) = found_prefix
        && let Some(content) = read_zip_string(archive, &format!("{prefix}plugin.toml"))
    {
        return Ok((prefix, content));
    }
    bail!("not a valid .yare extension package: missing `plugin.toml`")
}

fn read_zip_string<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> Option<String> {
    let mut file = archive.by_name(name).ok()?;
    let mut buf = String::new();
    file.read_to_string(&mut buf).ok()?;
    Some(buf)
}
