use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result};
use yare_remote::{EntryKind, RemoteEntry};

/// Lists a local directory into sorted `RemoteEntry` records (directories first, then A-Z).
pub fn list_local_dir(dir: &Path) -> Result<Vec<RemoteEntry>> {
    let rd = fs::read_dir(dir)
        .with_context(|| format!("failed to read local directory `{}`", dir.display()))?;
    let mut entries = Vec::new();
    for item in rd {
        let Ok(de) = item else { continue };
        let name = de.file_name().to_string_lossy().into_owned();
        let path = de.path();
        let meta = fs::symlink_metadata(&path).ok();
        let kind = match meta.as_ref().map(|m| m.file_type()) {
            Some(ft) if ft.is_dir() => EntryKind::Directory,
            Some(ft) if ft.is_file() => EntryKind::File,
            Some(ft) if ft.is_symlink() => {
                if fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false) {
                    EntryKind::Directory
                } else {
                    EntryKind::Symlink
                }
            }
            _ => EntryKind::Other,
        };
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified_epoch_secs = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());

        entries.push(RemoteEntry {
            name,
            path: path.to_string_lossy().into_owned(),
            kind,
            size,
            modified_epoch_secs,
            permissions: None,
        });
    }

    entries.sort_by(|a, b| {
        let a_dir = a.kind == EntryKind::Directory;
        let b_dir = b.kind == EntryKind::Directory;
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

pub fn join_local_path(parent: &str, child: &str) -> String {
    PathBuf::from(parent)
        .join(child.trim())
        .to_string_lossy()
        .into_owned()
}

pub fn parent_local_path(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string())
}

pub fn local_file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

pub fn create_local_file(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create parent directory `{}`", parent.display()))?;
    }
    fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .with_context(|| format!("failed to create `{}`", path.display()))?;
    Ok(())
}

pub fn create_local_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)
        .with_context(|| format!("failed to create directory `{}`", path.display()))
}

pub fn rename_local(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to)
        .with_context(|| format!("failed to rename `{}` to `{}`", from.display(), to.display()))
}

pub fn remove_local_entry(path: &Path, is_dir: bool) -> Result<()> {
    if is_dir {
        fs::remove_dir_all(path)
            .with_context(|| format!("failed to delete folder `{}`", path.display()))
    } else {
        fs::remove_file(path)
            .with_context(|| format!("failed to delete file `{}`", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_creates_renames_and_deletes_local_entries() {
        let base = std::env::temp_dir().join(format!("yare_local_fs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        create_local_dir(&base.join("sub")).unwrap();
        create_local_file(&base.join("beta.txt")).unwrap();
        create_local_file(&base.join("alpha.rs")).unwrap();

        let entries = list_local_dir(&base).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "sub");
        assert_eq!(entries[0].kind, EntryKind::Directory);
        assert_eq!(entries[1].name, "alpha.rs");
        assert_eq!(entries[2].name, "beta.txt");

        rename_local(&base.join("beta.txt"), &base.join("gamma.txt")).unwrap();
        assert!(base.join("gamma.txt").exists());
        remove_local_entry(&base.join("gamma.txt"), false).unwrap();
        remove_local_entry(&base, true).unwrap();
        assert!(!base.exists());
    }
}
