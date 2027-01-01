use std::path::Path;
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, bail};
use tokio::io::AsyncReadExt;
use yare_protocol::{RpcEntryKind, RpcRemoteEntry};

/// Safety cap for remote direct-open reads (matches client editor limit).
/// Enforced BEFORE reading/transmitting so oversized files never clog the relay tunnel.
pub const MAX_READ_FILE_BYTES: u64 = 10 * 1024 * 1024;
const BINARY_SNIFF_THRESHOLD: u64 = 64 * 1024;
const BINARY_SNIFF_BYTES: usize = 4096;

#[cfg(unix)]
fn permissions_mode(meta: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(meta.permissions().mode())
}

#[cfg(not(unix))]
fn permissions_mode(_meta: &std::fs::Metadata) -> Option<u32> {
    None
}

fn modified_secs(meta: &std::fs::Metadata) -> Option<u64> {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
}

fn normalize_display_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[cfg(windows)]
    {
        raw.replace('\\', "/")
    }
    #[cfg(not(windows))]
    {
        raw.into_owned()
    }
}

pub async fn list_dir(path: &str) -> Result<Vec<RpcRemoteEntry>> {
    let mut rd = tokio::fs::read_dir(path)
        .await
        .with_context(|| format!("failed to read directory `{path}`"))?;

    let mut entries = Vec::new();
    while let Some(entry) = rd.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let entry_path = entry.path();
        let Ok(symlink_meta) = tokio::fs::symlink_metadata(&entry_path).await else {
            continue;
        };
        let ft = symlink_meta.file_type();
        let mut kind = if ft.is_dir() {
            RpcEntryKind::Directory
        } else if ft.is_file() {
            RpcEntryKind::File
        } else if ft.is_symlink() {
            RpcEntryKind::Symlink
        } else {
            RpcEntryKind::Other
        };

        let mut meta_for_size = symlink_meta;
        if kind == RpcEntryKind::Symlink
            && let Ok(target_meta) = tokio::fs::metadata(&entry_path).await
        {
            if target_meta.is_dir() {
                kind = RpcEntryKind::Directory;
            }
            meta_for_size = target_meta;
        }

        entries.push(RpcRemoteEntry {
            name,
            path: normalize_display_path(&entry_path),
            kind,
            size: meta_for_size.len(),
            modified_epoch_secs: modified_secs(&meta_for_size),
            permissions: permissions_mode(&meta_for_size),
        });
    }

    entries.sort_by(|a, b| {
        let a_dir = a.kind == RpcEntryKind::Directory;
        let b_dir = b.kind == RpcEntryKind::Directory;
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });

    Ok(entries)
}

pub async fn stat(path: &str) -> Result<RpcRemoteEntry> {
    let meta = tokio::fs::metadata(path)
        .await
        .with_context(|| format!("failed to stat `{path}`"))?;
    let kind = if meta.is_dir() {
        RpcEntryKind::Directory
    } else if meta.is_file() {
        RpcEntryKind::File
    } else {
        RpcEntryKind::Other
    };
    let name = Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());

    Ok(RpcRemoteEntry {
        name,
        path: normalize_display_path(Path::new(path)),
        kind,
        size: meta.len(),
        modified_epoch_secs: modified_secs(&meta),
        permissions: permissions_mode(&meta),
    })
}

pub async fn read_file(path: &str) -> Result<Vec<u8>> {
    let meta = tokio::fs::metadata(path)
        .await
        .with_context(|| format!("failed to stat `{path}`"))?;
    if meta.is_dir() {
        bail!("`{path}` is a directory");
    }
    let size = meta.len();
    if size > MAX_READ_FILE_BYTES {
        bail!(
            "file is {:.1} MiB (exceeds 10 MiB remote editor limit)",
            size as f64 / (1024.0 * 1024.0)
        );
    }
    // For larger files (> 64 KiB), sniff the first 4 KiB first so accidental clicks on
    // compiled binaries/images/archives fail instantly without wasting relay bandwidth.
    if size > BINARY_SNIFF_THRESHOLD {
        let mut file = tokio::fs::File::open(path)
            .await
            .with_context(|| format!("failed to open `{path}`"))?;
        let mut head = vec![0u8; BINARY_SNIFF_BYTES.min(size as usize)];
        let n = file
            .read(&mut head)
            .await
            .with_context(|| format!("failed to read `{path}`"))?;
        head.truncate(n);
        if head.contains(&0) {
            bail!("Binary file detected; text editor only opens UTF-8 source files.");
        }
        let mut buf = Vec::with_capacity(size as usize);
        buf.extend_from_slice(&head);
        file.read_to_end(&mut buf)
            .await
            .with_context(|| format!("failed to read `{path}`"))?;
        return Ok(buf);
    }
    tokio::fs::read(path)
        .await
        .with_context(|| format!("failed to read `{path}`"))
}

pub async fn write_file(path: &str, data: &[u8]) -> Result<()> {
    tokio::fs::write(path, data)
        .await
        .with_context(|| format!("failed to write `{path}`"))
}

pub async fn create_file(path: &str) -> Result<()> {
    tokio::fs::write(path, b"")
        .await
        .with_context(|| format!("failed to create file `{path}`"))
}

pub async fn create_dir(path: &str) -> Result<()> {
    tokio::fs::create_dir_all(path)
        .await
        .with_context(|| format!("failed to create directory `{path}`"))
}

pub async fn rename(from: &str, to: &str) -> Result<()> {
    tokio::fs::rename(from, to)
        .await
        .with_context(|| format!("failed to rename `{from}` to `{to}`"))
}

pub async fn remove_file(path: &str) -> Result<()> {
    tokio::fs::remove_file(path)
        .await
        .with_context(|| format!("failed to remove file `{path}`"))
}

pub async fn remove_dir(path: &str) -> Result<()> {
    tokio::fs::remove_dir(path)
        .await
        .with_context(|| format!("failed to remove directory `{path}`"))
}

pub fn resolve_default_root(configured: Option<&str>) -> String {
    if let Some(root) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        return normalize_display_path(Path::new(root));
    }
    if let Some(home) = dirs::home_dir() {
        return normalize_display_path(&home);
    }
    std::env::current_dir()
        .map(|p| normalize_display_path(&p))
        .unwrap_or_else(|_| "/".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn read_file_rejects_oversized_and_binary_files_early() {
        let dir = std::env::temp_dir().join(format!("yare_fs_ops_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);

        // 1. Small UTF-8 text file succeeds
        let small = dir.join("small.txt");
        std::fs::write(&small, "hello yare\n").unwrap();
        let bytes = read_file(small.to_str().unwrap()).await.unwrap();
        assert_eq!(bytes, b"hello yare\n");

        // 2. Oversized (> 10 MiB) file fails immediately via metadata check
        let big = dir.join("big.bin");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(MAX_READ_FILE_BYTES + 1024).unwrap();
        drop(f);
        let big_err = read_file(big.to_str().unwrap()).await.unwrap_err();
        assert!(
            big_err.to_string().contains("exceeds 10 MiB"),
            "unexpected oversized error: {big_err}"
        );

        // 3. Large (> 64 KiB) binary file fails immediately via 4 KiB header sniff
        let bin = dir.join("elf.bin");
        let mut payload = vec![b'A'; 80 * 1024];
        payload[12] = 0;
        std::fs::write(&bin, &payload).unwrap();
        let bin_err = read_file(bin.to_str().unwrap()).await.unwrap_err();
        assert!(
            bin_err.to_string().contains("Binary file"),
            "unexpected binary error: {bin_err}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
