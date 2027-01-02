use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use russh::Disconnect;
use russh::client::{self, Handle};
use russh::keys::{
    HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, known_hosts, load_secret_key,
};
use russh_sftp::client::SftpSession;
use tokio::sync::oneshot;

use crate::backend::RemoteBackend;
use crate::config::{AuthConfig, ConnectCredentials, HostProfile, expand_local_tilde};
use crate::ssh::{pty, sftp};
use crate::types::{
    ConnectionInfo, ExecOutput, HostKeyDecision, HostKeyPrompt, PtySession, RemoteEntry,
    StdioSession,
};

/// Callback used to confirm unknown or changed SSH host keys.
pub type HostKeyVerifier = Arc<dyn Fn(HostKeyPrompt) + Send + Sync>;

pub(crate) struct SshClientHandler {
    host: String,
    port: u16,
    verifier: Option<HostKeyVerifier>,
    check_known_hosts_file: bool,
}

impl client::Handler for SshClientHandler {
    type Error = anyhow::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let pubkey = server_public_key.public_key();
        let mut key_changed = false;

        if self.check_known_hosts_file {
            match known_hosts::check_known_hosts(&self.host, self.port, &pubkey) {
                Ok(true) => return Ok(true),
                Ok(false) => {}
                Err(russh::keys::Error::KeyChanged { .. }) => {
                    key_changed = true;
                }
                Err(err) => {
                    tracing::debug!("known_hosts lookup skipped/failed: {err}");
                }
            }
        }

        let Some(verifier) = &self.verifier else {
            // If no interactive verifier is registered, reject unknown/changed host keys safely.
            return Ok(false);
        };

        let fingerprint = pubkey.fingerprint(HashAlg::Sha256).to_string();
        let algorithm = pubkey.algorithm().to_string();
        let (tx, rx) = oneshot::channel();
        verifier(HostKeyPrompt {
            host: self.host.clone(),
            port: self.port,
            algorithm,
            fingerprint,
            key_changed,
            responder: tx,
        });

        match rx.await {
            Ok(HostKeyDecision::AcceptOnce) => Ok(true),
            Ok(HostKeyDecision::AcceptAndTrust) => {
                if self.check_known_hosts_file
                    && !key_changed
                    && let Err(err) =
                        known_hosts::learn_known_hosts(&self.host, self.port, &pubkey)
                {
                    tracing::warn!("failed to append host key to known_hosts: {err}");
                }
                Ok(true)
            }
            Ok(HostKeyDecision::Reject) | Err(_) => Ok(false),
        }
    }
}

/// Pure-SSH Phase 1 implementation of `RemoteBackend` (zero remote agent deployment).
pub struct SshBackend {
    handle: Arc<Handle<SshClientHandler>>,
    sftp: Arc<SftpSession>,
    info: ConnectionInfo,
}

impl SshBackend {
    pub async fn connect(
        profile: &HostProfile,
        credentials: &ConnectCredentials,
        verifier: Option<HostKeyVerifier>,
    ) -> Result<Self> {
        Self::connect_with_options(profile, credentials, verifier, true).await
    }

    pub async fn connect_with_options(
        profile: &HostProfile,
        credentials: &ConnectCredentials,
        verifier: Option<HostKeyVerifier>,
        check_known_hosts_file: bool,
    ) -> Result<Self> {
        if profile.host.trim().is_empty() {
            bail!("SSH host cannot be empty");
        }
        if profile.username.trim().is_empty() {
            bail!("SSH username cannot be empty");
        }

        let mut ssh_cfg = client::Config::default();
        ssh_cfg.keepalive_interval = Some(Duration::from_secs(20));
        ssh_cfg.keepalive_max = 3;
        ssh_cfg.inactivity_timeout = None;

        let handler = SshClientHandler {
            host: profile.host.clone(),
            port: profile.port,
            verifier,
            check_known_hosts_file,
        };

        let addr = (profile.host.as_str(), profile.port);
        let mut handle = tokio::time::timeout(
            Duration::from_secs(20),
            client::connect(Arc::new(ssh_cfg), addr, handler),
        )
        .await
        .map_err(|_| anyhow!("SSH connection timed out ({}:{})", profile.host, profile.port))?
        .with_context(|| format!("failed to connect to {}:{}", profile.host, profile.port))?;

        match &profile.auth {
            AuthConfig::KeyFile { path } => {
                let expanded = expand_local_tilde(path);
                let passphrase = credentials
                    .key_passphrase
                    .as_deref()
                    .filter(|s| !s.is_empty());
                let key_pair = load_secret_key(&expanded, passphrase).with_context(|| {
                    format!("failed to load SSH private key from {}", expanded.display())
                })?;
                let hash_alg = handle
                    .best_supported_rsa_hash()
                    .await
                    .ok()
                    .flatten()
                    .flatten();
                let auth_res = handle
                    .authenticate_publickey(
                        &profile.username,
                        PrivateKeyWithHashAlg::new(Arc::new(key_pair), hash_alg),
                    )
                    .await
                    .context("public key authentication failed")?;
                if !auth_res.success() {
                    bail!(
                        "SSH public key authentication rejected for {}@{}",
                        profile.username,
                        profile.host
                    );
                }
            }
            AuthConfig::AskPassword => {
                let password = credentials
                    .password
                    .as_deref()
                    .ok_or_else(|| anyhow!("password is required for authentication"))?;
                let auth_res = handle
                    .authenticate_password(&profile.username, password)
                    .await
                    .context("password authentication failed")?;
                if !auth_res.success() {
                    bail!(
                        "SSH password authentication rejected for {}@{}",
                        profile.username,
                        profile.host
                    );
                }
            }
        }

        // Open shared SFTP subsystem session over the authenticated SSH connection.
        let sftp_channel = handle
            .channel_open_session()
            .await
            .context("failed to open SSH channel for SFTP")?;
        sftp_channel
            .request_subsystem(true, "sftp")
            .await
            .context("failed to start remote SFTP subsystem")?;
        let sftp_session = SftpSession::new(sftp_channel.into_stream())
            .await
            .context("failed to initialize SFTP session")?;

        let root_dir = if profile.default_dir.trim().is_empty() {
            sftp_session
                .canonicalize(".")
                .await
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "/".to_string())
        } else {
            profile.default_dir.trim().to_string()
        };

        let info = ConnectionInfo {
            label: profile.display_label(),
            host: profile.host.clone(),
            port: profile.port,
            username: profile.username.clone(),
            root_dir,
            remote_os: None,
            remote_arch: None,
        };

        Ok(Self {
            handle: Arc::new(handle),
            sftp: Arc::new(sftp_session),
            info,
        })
    }
}

#[async_trait]
impl RemoteBackend for SshBackend {
    async fn list_dir(&self, path: &str) -> Result<Vec<RemoteEntry>> {
        sftp::list_dir(&self.sftp, path).await
    }

    async fn stat(&self, path: &str) -> Result<RemoteEntry> {
        sftp::stat(&self.sftp, path).await
    }

    async fn read_file(&self, path: &str) -> Result<Vec<u8>> {
        sftp::read_file(&self.sftp, path).await
    }

    async fn write_file(&self, path: &str, data: &[u8]) -> Result<()> {
        sftp::write_file(&self.sftp, path, data).await
    }

    async fn create_file(&self, path: &str) -> Result<()> {
        sftp::create_file(&self.sftp, path).await
    }

    async fn create_dir(&self, path: &str) -> Result<()> {
        sftp::create_dir(&self.sftp, path).await
    }

    async fn rename(&self, from: &str, to: &str) -> Result<()> {
        sftp::rename(&self.sftp, from, to).await
    }

    async fn remove_file(&self, path: &str) -> Result<()> {
        sftp::remove_file(&self.sftp, path).await
    }

    async fn remove_dir(&self, path: &str) -> Result<()> {
        sftp::remove_dir(&self.sftp, path).await
    }

    async fn resolve_home_dir(&self) -> Result<String> {
        let resolved = self
            .sftp
            .canonicalize(".")
            .await
            .context("failed to resolve remote home directory")?;
        Ok(resolved.to_string())
    }

    async fn open_pty(&self, cols: u32, rows: u32, cwd: Option<&str>) -> Result<PtySession> {
        pty::open_pty(&self.handle, cols, rows, cwd).await
    }

    async fn exec_command(&self, command: &str, cwd: Option<&str>) -> Result<ExecOutput> {
        pty::exec_command(&self.handle, command, cwd).await
    }

    async fn spawn_stdio(&self, command: &str, cwd: Option<&str>) -> Result<StdioSession> {
        pty::spawn_stdio(&self.handle, command, cwd).await
    }

    fn connection_info(&self) -> ConnectionInfo {
        self.info.clone()
    }

    async fn disconnect(&self) -> Result<()> {
        let _ = self.sftp.close().await;
        let _ = self
            .handle
            .disconnect(Disconnect::ByApplication, "yare disconnected", "en")
            .await;
        Ok(())
    }
}
