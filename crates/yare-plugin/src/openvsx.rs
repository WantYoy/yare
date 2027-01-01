use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Default OpenVSX Registry API endpoint (compatible with VS Code `.vsix` extensions).
pub const DEFAULT_OPENVSX_URL: &str = "https://open-vsx.org/api";

/// Maximum `.vsix` download size (100 MiB safety cap).
const MAX_VSIX_DOWNLOAD_BYTES: usize = 100 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenVsxExtension {
    pub id: String,
    pub namespace: String,
    pub name: String,
    pub display_name: String,
    pub version: String,
    pub description: String,
    pub download_count: u64,
    pub verified: bool,
    pub download_url: String,
}

#[derive(Debug, Clone, Default)]
pub struct OpenVsxSearchResponse {
    pub total_size: u64,
    pub extensions: Vec<OpenVsxExtension>,
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("yare/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .context("failed to build OpenVSX HTTP client")
}

/// Searches OpenVSX (or a user-configured compatible registry mirror) for VS Code `.vsix` extensions.
pub async fn search_openvsx(
    base_url: &str,
    query: &str,
    category: Option<&str>,
    size: usize,
) -> Result<OpenVsxSearchResponse> {
    let base = base_url.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        DEFAULT_OPENVSX_URL
    } else {
        base
    };
    let client = build_http_client(20)?;
    let url = format!("{base}/-/search");

    let mut params: Vec<(&str, String)> = vec![
        ("size", size.clamp(1, 50).to_string()),
        ("sortBy", "relevance".to_string()),
    ];
    let q = query.trim();
    if !q.is_empty() {
        params.push(("query", q.to_string()));
    } else {
        params[1] = ("sortBy", "downloadCount".to_string());
    }
    if let Some(cat) = category.map(str::trim).filter(|c| !c.is_empty()) {
        params.push(("category", cat.to_string()));
    }

    let resp = client
        .get(&url)
        .query(&params)
        .send()
        .await
        .with_context(|| format!("OpenVSX search request failed (`{url}`)"))?;
    if !resp.status().is_success() {
        bail!("OpenVSX returned HTTP {}", resp.status());
    }

    let raw: RawSearchResponse = resp
        .json()
        .await
        .context("failed to decode OpenVSX search JSON")?;

    let extensions = raw
        .extensions
        .into_iter()
        .filter_map(|ext| {
            let download_url = ext.files.and_then(|f| f.download)?;
            if download_url.trim().is_empty() {
                return None;
            }
            let id = format!("{}.{}", ext.namespace, ext.name);
            let display_name = ext
                .display_name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| ext.name.clone());
            Some(OpenVsxExtension {
                id,
                namespace: ext.namespace,
                name: ext.name,
                display_name,
                version: ext.version.unwrap_or_default(),
                description: ext.description.unwrap_or_default(),
                download_count: ext.download_count.unwrap_or(0),
                verified: ext.verified.unwrap_or(false),
                download_url,
            })
        })
        .collect();

    Ok(OpenVsxSearchResponse {
        total_size: raw.total_size.unwrap_or(0),
        extensions,
    })
}

/// Downloads a `.vsix` package binary directly from OpenVSX (or any HTTPS URL).
pub async fn download_vsix(download_url: &str) -> Result<Vec<u8>> {
    let client = build_http_client(120)?;
    let resp = client
        .get(download_url)
        .send()
        .await
        .with_context(|| format!("failed to download VSIX from `{download_url}`"))?;
    if !resp.status().is_success() {
        bail!("VSIX download returned HTTP {}", resp.status());
    }
    if let Some(cl) = resp.content_length()
        && cl as usize > MAX_VSIX_DOWNLOAD_BYTES
    {
        bail!(
            "VSIX package is {:.1} MiB (exceeds 100 MiB safety cap)",
            cl as f64 / (1024.0 * 1024.0)
        );
    }
    let bytes = resp
        .bytes()
        .await
        .context("failed while reading VSIX response body")?;
    if bytes.len() > MAX_VSIX_DOWNLOAD_BYTES {
        bail!("VSIX package exceeds 100 MiB safety cap");
    }
    Ok(bytes.to_vec())
}

#[derive(Deserialize)]
struct RawSearchResponse {
    #[serde(rename = "totalSize")]
    total_size: Option<u64>,
    #[serde(default)]
    extensions: Vec<RawExtension>,
}

#[derive(Deserialize)]
struct RawExtension {
    namespace: String,
    name: String,
    version: Option<String>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    description: Option<String>,
    #[serde(rename = "downloadCount")]
    download_count: Option<u64>,
    verified: Option<bool>,
    files: Option<RawFiles>,
}

#[derive(Deserialize)]
struct RawFiles {
    download: Option<String>,
}
