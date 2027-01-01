use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Default OpenVSX Registry API endpoint (compatible with VS Code `.vsix` extensions).
pub const DEFAULT_OPENVSX_URL: &str = "https://open-vsx.org/api";

/// Maximum `.vsix` download size (100 MiB safety cap).
const MAX_VSIX_DOWNLOAD_BYTES: usize = 100 * 1024 * 1024;

/// Maximum README text size fetched from OpenVSX (512 KiB safety cap).
const MAX_README_BYTES: usize = 512 * 1024;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenVsxExtensionDetails {
    pub id: String,
    pub namespace: String,
    pub name: String,
    pub display_name: String,
    pub version: String,
    pub description: String,
    pub publisher: String,
    pub verified: bool,
    pub download_count: u64,
    pub average_rating: Option<f64>,
    pub review_count: u64,
    pub timestamp: Option<String>,
    pub license: Option<String>,
    pub repository: Option<String>,
    pub homepage: Option<String>,
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub download_url: String,
    pub openvsx_url: String,
    pub readme_markdown: Option<String>,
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

/// Downloads full metadata and README markdown for a specific OpenVSX extension.
pub async fn fetch_openvsx_details(
    base_url: &str,
    namespace: &str,
    name: &str,
) -> Result<OpenVsxExtensionDetails> {
    let base = base_url.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        DEFAULT_OPENVSX_URL
    } else {
        base
    };
    let client = build_http_client(20)?;
    let url = format!("{base}/{namespace}/{name}");
    let resp = client
        .get(&url)
        .send()
        .await
        .with_context(|| format!("OpenVSX details request failed (`{url}`)"))?;
    if !resp.status().is_success() {
        bail!("OpenVSX details returned HTTP {}", resp.status());
    }
    let raw: RawDetailResponse = resp
        .json()
        .await
        .context("failed to decode OpenVSX details JSON")?;

    let readme_url = raw.files.as_ref().and_then(|f| f.readme.clone());
    let download_url = raw
        .files
        .as_ref()
        .and_then(|f| f.download.clone())
        .unwrap_or_default();

    let mut readme_markdown = None;
    if let Some(r_url) = readme_url.filter(|u| !u.trim().is_empty())
        && let Ok(r_resp) = client.get(&r_url).send().await
        && r_resp.status().is_success()
        && let Ok(bytes) = r_resp.bytes().await
    {
        let slice = if bytes.len() > MAX_README_BYTES {
            &bytes[..MAX_README_BYTES]
        } else {
            &bytes
        };
        readme_markdown = Some(String::from_utf8_lossy(slice).into_owned());
    }

    let id = format!("{}.{}", raw.namespace, raw.name);
    let display_name = raw
        .display_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| raw.name.clone());
    let publisher = raw
        .published_by
        .and_then(|p| p.full_name.or(p.login_name))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| raw.namespace.clone());
    let openvsx_url = format!("https://open-vsx.org/extension/{}/{}", raw.namespace, raw.name);

    Ok(OpenVsxExtensionDetails {
        id,
        namespace: raw.namespace,
        name: raw.name,
        display_name,
        version: raw.version.unwrap_or_default(),
        description: raw.description.unwrap_or_default(),
        publisher,
        verified: raw.verified.unwrap_or(false),
        download_count: raw.download_count.unwrap_or(0),
        average_rating: raw.average_rating,
        review_count: raw.review_count.unwrap_or(0),
        timestamp: raw.timestamp,
        license: raw.license.filter(|s| !s.trim().is_empty()),
        repository: raw.repository.filter(|s| !s.trim().is_empty()),
        homepage: raw.homepage.filter(|s| !s.trim().is_empty()),
        categories: raw.categories,
        tags: raw.tags,
        download_url,
        openvsx_url,
        readme_markdown,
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
    readme: Option<String>,
}

#[derive(Deserialize)]
struct RawPublisher {
    #[serde(rename = "loginName")]
    login_name: Option<String>,
    #[serde(rename = "fullName")]
    full_name: Option<String>,
}

#[derive(Deserialize)]
struct RawDetailResponse {
    namespace: String,
    name: String,
    version: Option<String>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    description: Option<String>,
    #[serde(rename = "publishedBy")]
    published_by: Option<RawPublisher>,
    #[serde(rename = "downloadCount")]
    download_count: Option<u64>,
    #[serde(rename = "averageRating")]
    average_rating: Option<f64>,
    #[serde(rename = "reviewCount")]
    review_count: Option<u64>,
    verified: Option<bool>,
    timestamp: Option<String>,
    license: Option<String>,
    repository: Option<String>,
    homepage: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    files: Option<RawFiles>,
}
