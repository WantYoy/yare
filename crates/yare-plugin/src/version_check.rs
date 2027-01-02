use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::{LspInstallMethod, PluginLspConfig};

/// Latest upstream LSP release version discovered from a public package/release registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamVersionInfo {
    pub version: String,
    pub source: String,
}

/// Queries the first queryable upstream registry declared in `lsp.install` to discover
/// the latest available release version (pure in-memory HTTP metadata, zero disk cache).
pub async fn fetch_latest_lsp_version(
    lsp: &PluginLspConfig,
) -> Result<Option<UpstreamVersionInfo>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent(concat!("yare/", env!("CARGO_PKG_VERSION")))
        .build()
        .context("failed to build HTTP client for LSP version check")?;

    for method in &lsp.install {
        let fetched = match method {
            LspInstallMethod::GoSandbox { module, .. } => {
                fetch_go_proxy_latest(&client, module).await
            }
            LspInstallMethod::GithubRelease { repo, .. } => {
                fetch_github_latest(&client, repo).await
            }
            LspInstallMethod::PythonVenv {
                package, packages, ..
            } => {
                let pkg = package
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| packages.first().map(String::as_str));
                if let Some(p) = pkg {
                    fetch_pypi_latest(&client, p).await
                } else {
                    continue;
                }
            }
            LspInstallMethod::NpmLocal {
                packages,
                version_package,
                ..
            } => {
                let pkg = version_package
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| packages.last().map(String::as_str));
                if let Some(p) = pkg {
                    fetch_npm_latest(&client, p).await
                } else {
                    continue;
                }
            }
            LspInstallMethod::CargoSandbox { package, .. } => {
                fetch_crates_io_latest(&client, package).await
            }
            LspInstallMethod::Package { .. } | LspInstallMethod::Command { .. } => continue,
        };

        if let Ok(Some(info)) = fetched {
            return Ok(Some(info));
        }
    }

    Ok(None)
}

async fn fetch_go_proxy_latest(
    client: &reqwest::Client,
    module: &str,
) -> Result<Option<UpstreamVersionInfo>> {
    let mod_clean = module
        .trim()
        .split('@')
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    if mod_clean.is_empty() {
        return Ok(None);
    }
    let escaped = escape_go_module_path(mod_clean);
    let url = format!("https://proxy.golang.org/{escaped}/@latest");
    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: Value = resp.json().await?;
    let version = json
        .get("Version")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Ok(version.map(|v| UpstreamVersionInfo {
        version: v,
        source: "proxy.golang.org".to_string(),
    }))
}

async fn fetch_github_latest(
    client: &reqwest::Client,
    repo: &str,
) -> Result<Option<UpstreamVersionInfo>> {
    let repo = repo.trim().trim_matches('/');
    if repo.is_empty() {
        return Ok(None);
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: Value = resp.json().await?;
    let version = json
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Ok(version.map(|v| UpstreamVersionInfo {
        version: v,
        source: format!("GitHub ({repo})"),
    }))
}

async fn fetch_pypi_latest(
    client: &reqwest::Client,
    package: &str,
) -> Result<Option<UpstreamVersionInfo>> {
    let pkg = package.trim();
    if pkg.is_empty() {
        return Ok(None);
    }
    let url = format!("https://pypi.org/pypi/{pkg}/json");
    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: Value = resp.json().await?;
    let version = json
        .get("info")
        .and_then(|i| i.get("version"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Ok(version.map(|v| UpstreamVersionInfo {
        version: v,
        source: "PyPI".to_string(),
    }))
}

async fn fetch_npm_latest(
    client: &reqwest::Client,
    package: &str,
) -> Result<Option<UpstreamVersionInfo>> {
    let pkg = package.trim();
    if pkg.is_empty() {
        return Ok(None);
    }
    let url = format!("https://registry.npmjs.org/{pkg}/latest");
    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: Value = resp.json().await?;
    let version = json
        .get("version")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Ok(version.map(|v| UpstreamVersionInfo {
        version: v,
        source: "npm".to_string(),
    }))
}

async fn fetch_crates_io_latest(
    client: &reqwest::Client,
    package: &str,
) -> Result<Option<UpstreamVersionInfo>> {
    let pkg = package.trim();
    if pkg.is_empty() {
        return Ok(None);
    }
    let url = format!("https://crates.io/api/v1/crates/{pkg}");
    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: Value = resp.json().await?;
    let version = json
        .get("crate")
        .and_then(|c| c.get("max_stable_version").or_else(|| c.get("newest_version")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Ok(version.map(|v| UpstreamVersionInfo {
        version: v,
        source: "crates.io".to_string(),
    }))
}

fn escape_go_module_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if c.is_ascii_uppercase() {
            out.push('!');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Compares a raw `--version` output string from an installed LSP binary against an upstream
/// release version/tag (supporting both `YYYY-MM-DD` date tags and `X.Y.Z` semver strings).
/// Returns `true` only when `latest_raw` is strictly newer than `installed_raw`.
pub fn is_newer_version(installed_raw: &str, latest_raw: &str) -> bool {
    if let Some(latest_date) = extract_iso_date(latest_raw)
        && let Some(inst_date) = extract_iso_date(installed_raw)
    {
        return latest_date > inst_date;
    }

    if let (Some(inst_ver), Some(latest_ver)) = (
        extract_semver_tuple(installed_raw),
        extract_semver_tuple(latest_raw),
    ) {
        return latest_ver > inst_ver;
    }

    false
}

/// Extracts a concise display version from verbose `--version` output (e.g.
/// `"Ubuntu clangd version 14.0.0-1ubuntu1"` -> `"14.0.0"`,
/// `"rust-analyzer 0.3.2200 (abc 2025-01-13)"` -> `"2025-01-13"` or `"0.3.2200"`).
pub fn compact_version_display(raw: &str) -> String {
    if let Some(d) = extract_iso_date(raw) {
        return d.to_string();
    }
    if let Some((maj, min, pat)) = extract_semver_tuple(raw) {
        return format!("{maj}.{min}.{pat}");
    }
    raw.trim().chars().take(36).collect()
}

fn extract_iso_date(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    for i in 0..=(bytes.len() - 10) {
        let w = &bytes[i..(i + 10)];
        if w[0..4].iter().all(u8::is_ascii_digit)
            && w[4] == b'-'
            && w[5..7].iter().all(u8::is_ascii_digit)
            && w[7] == b'-'
            && w[8..10].iter().all(u8::is_ascii_digit)
            && (w[0] == b'2' && w[1] == b'0')
        {
            return std::str::from_utf8(w).ok();
        }
    }
    None
}

fn extract_semver_tuple(s: &str) -> Option<(u64, u64, u64)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let prev_ok = i == 0
                || !bytes[i - 1].is_ascii_alphanumeric()
                || matches!(bytes[i - 1], b'v' | b'V');
            if prev_ok {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b'.' {
                    let maj = s[start..i].parse::<u64>().ok()?;
                    i += 1;
                    let m_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i > m_start {
                        let min = s[m_start..i].parse::<u64>().ok()?;
                        let mut pat = 0u64;
                        if i < bytes.len() && bytes[i] == b'.' {
                            i += 1;
                            let p_start = i;
                            while i < bytes.len() && bytes[i].is_ascii_digit() {
                                i += 1;
                            }
                            if i > p_start {
                                pat = s[p_start..i].parse::<u64>().unwrap_or(0);
                            }
                        }
                        return Some((maj, min, pat));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_and_date_tags_across_real_lsp_outputs() {
        // clangd (apt v14 vs GitHub 19.1.2)
        assert!(is_newer_version(
            "Ubuntu clangd version 14.0.0-1ubuntu1.1",
            "19.1.2"
        ));
        assert!(!is_newer_version("clangd version 19.1.2", "19.1.2"));

        // gopls
        assert!(is_newer_version(
            "golang.org/x/tools/gopls v0.16.2",
            "v0.18.1"
        ));
        assert!(!is_newer_version(
            "golang.org/x/tools/gopls v0.18.1",
            "v0.18.1"
        ));

        // basedpyright
        assert!(is_newer_version("basedpyright 1.28.0", "1.29.2"));
        assert!(!is_newer_version("basedpyright 1.29.2", "1.29.2"));

        // rust-analyzer / marksman date tags
        assert!(is_newer_version(
            "rust-analyzer 0.3.2200-standalone (abc1234 2025-01-13)",
            "2026-04-06"
        ));
        assert!(!is_newer_version(
            "rust-analyzer 0.3.2900-standalone (def5678 2026-04-06)",
            "2026-04-06"
        ));
        assert!(is_newer_version("2024-12-18", "2025-03-01"));

        // Go module path escaping
        assert_eq!(
            escape_go_module_path("github.com/Azure/go-Tools"),
            "github.com/!azure/go-!tools"
        );
    }
}
