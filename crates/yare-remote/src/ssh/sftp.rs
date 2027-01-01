use anyhow::{Context, Result, bail};
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::FileType;
use tokio::io::AsyncReadExt;

use crate::types::{EntryKind, RemoteEntry, join_remote_path, remote_file_name};

const MAX_READ_FILE_BYTES: u64 = 10 * 1024 * 1024;
const BINARY_SNIFF_THRESHOLD: u64 = 64 * 1024;
const BINARY_SNIFF_BYTES: usize = 4096;

fn map_file_type(ft: FileType) -> EntryKind {
    match ft {
        FileType::Dir => EntryKind::Directory,
        FileType::File => EntryKind::File,
        FileType::Symlink => EntryKind::Symlink,
        FileType::Other => EntryKind::Other,
    }
}

pub async fn list_dir(sftp: &SftpSession, path: &str) -> Result<Vec<RemoteEntry>> {
    let read_dir = sftp
        .read_dir(path)
        .await
        .with_context(|| format!("failed to list remote directory `{path}`"))?;

    let mut entries = Vec::new();
    for entry in read_dir {
        let name = entry.file_name().to_string();
        if name == "." || name == ".." {
            continue;
        }
        let meta = entry.metadata();
        let full_path = join_remote_path(path, &name);
        let mut kind = map_file_type(meta.file_type());

        // Resolve symlinks lightly so symlinked directories expand cleanly in the file tree.
        if kind == EntryKind::Symlink
            && let Ok(target_meta) = sftp.metadata(full_path.as_str()).await
            && target_meta.is_dir()
        {
            kind = EntryKind::Directory;
        }

        entries.push(RemoteEntry {
            name,
            path: full_path,
            kind,
            size: meta.size.unwrap_or(0),
            modified_epoch_secs: meta.mtime.map(u64::from),
            permissions: meta.permissions,
        });
    }

    // Directories first, then case-insensitive alphabetical order.
    entries.sort_by(|a, b| {
        let a_dir = a.kind == EntryKind::Directory;
        let b_dir = b.kind == EntryKind::Directory;
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });

    Ok(entries)
}

pub async fn stat(sftp: &SftpSession, path: &str) -> Result<RemoteEntry> {
    let meta = sftp
        .metadata(path)
        .await
        .with_context(|| format!("failed to stat remote path `{path}`"))?;
    Ok(RemoteEntry {
        name: remote_file_name(path).to_string(),
        path: path.to_string(),
        kind: map_file_type(meta.file_type()),
        size: meta.size.unwrap_or(0),
        modified_epoch_secs: meta.mtime.map(u64::from),
        permissions: meta.permissions,
    })
}

pub async fn read_file(sftp: &SftpSession, path: &str) -> Result<Vec<u8>> {
    if let Ok(meta) = sftp.metadata(path).await
        && let Some(size) = meta.size
    {
        if size > MAX_READ_FILE_BYTES {
            bail!(
                "file is {:.1} MiB (exceeds 10 MiB remote editor limit)",
                size as f64 / (1024.0 * 1024.0)
            );
        }
        if size > BINARY_SNIFF_THRESHOLD {
            let mut file = sftp
                .open(path)
                .await
                .with_context(|| format!("failed to open remote file `{path}`"))?;
            let mut head = vec![0u8; BINARY_SNIFF_BYTES.min(size as usize)];
            let n = file
                .read(&mut head)
                .await
                .with_context(|| format!("failed to read remote file `{path}`"))?;
            head.truncate(n);
            if head.contains(&0) {
                bail!("Binary file detected; text editor only opens UTF-8 source files.");
            }
            let mut buf = Vec::with_capacity(size as usize);
            buf.extend_from_slice(&head);
            file.read_to_end(&mut buf)
                .await
                .with_context(|| format!("failed to read remote file `{path}`"))?;
            return Ok(buf);
        }
    }
    sftp.read(path)
        .await
        .with_context(|| format!("failed to read remote file `{path}`"))
}

pub async fn write_file(sftp: &SftpSession, path: &str, data: &[u8]) -> Result<()> {
    sftp.write(path, data)
        .await
        .with_context(|| format!("failed to write remote file `{path}`"))
}

pub async fn create_file(sftp: &SftpSession, path: &str) -> Result<()> {
    sftp.write(path, &[])
        .await
        .with_context(|| format!("failed to create remote file `{path}`"))
}

pub async fn create_dir(sftp: &SftpSession, path: &str) -> Result<()> {
    sftp.create_dir(path)
        .await
        .with_context(|| format!("failed to create remote directory `{path}`"))
}

pub async fn rename(sftp: &SftpSession, from: &str, to: &str) -> Result<()> {
    sftp.rename(from, to)
        .await
        .with_context(|| format!("failed to rename `{from}` to `{to}`"))
}

pub async fn remove_file(sftp: &SftpSession, path: &str) -> Result<()> {
    sftp.remove_file(path)
        .await
        .with_context(|| format!("failed to delete remote file `{path}`"))
}

pub async fn remove_dir(sftp: &SftpSession, path: &str) -> Result<()> {
    sftp.remove_dir(path)
        .await
        .with_context(|| format!("failed to delete remote directory `{path}`"))
}
