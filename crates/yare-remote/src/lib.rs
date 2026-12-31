pub mod backend;
pub mod config;
pub mod ssh;
pub mod types;

pub use backend::RemoteBackend;
pub use config::{
    AuthConfig, ConnectCredentials, EditorPreferences, HostProfile, QuickRunPreset, YareConfig,
    config_path, expand_local_tilde, load_config, load_ssh_config_hosts, save_config,
};
pub use ssh::{HostKeyVerifier, SshBackend};
pub use types::{
    ConnectionInfo, EntryKind, ExecOutput, HostKeyDecision, HostKeyPrompt, PtyEvent, PtySession,
    PtyWriter, RemoteEntry, join_remote_path, parent_remote_path, remote_file_name,
};

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::Cursor;
    use std::net::SocketAddr;
    use std::sync::Arc;
    use std::time::Duration;

    use russh::keys::{Algorithm, PrivateKey};
    use russh::server::{Auth, Msg, Server as _, Session};
    use russh::{Channel, ChannelId};
    use russh_sftp::protocol::{
        Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, Status, StatusCode,
        Version,
    };
    use tokio::net::TcpListener;
    use tokio::sync::Mutex;

    use super::*;

    #[test]
    fn posix_path_helpers_work() {
        assert_eq!(join_remote_path("/", "etc"), "/etc");
        assert_eq!(join_remote_path("/home/dev", "main.rs"), "/home/dev/main.rs");
        assert_eq!(join_remote_path("/home/dev/", "/sub"), "/home/dev/sub");
        assert_eq!(parent_remote_path("/home/dev/main.rs"), "/home/dev");
        assert_eq!(parent_remote_path("/etc"), "/");
        assert_eq!(remote_file_name("/home/dev/main.rs"), "main.rs");
    }

    #[test]
    fn ssh_config_parser_imports_non_wildcard_hosts() {
        let sample = r#"
Host *
    ServerAliveInterval 60

Host devbox
    HostName 10.0.0.12
    User alice
    Port 2222
    IdentityFile ~/.ssh/id_dev

Host prod-api !prod-bad
    HostName 192.168.1.99
    User deploy
"#;
        let mut reader = Cursor::new(sample.as_bytes());
        let hosts = config::parse_ssh_config_hosts(&mut reader);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].name, "devbox");
        assert_eq!(hosts[0].host, "10.0.0.12");
        assert_eq!(hosts[0].port, 2222);
        assert_eq!(hosts[0].username, "alice");
        assert!(hosts[0].from_ssh_config);
        assert_eq!(hosts[1].name, "prod-api");
        assert_eq!(hosts[1].host, "192.168.1.99");
        assert_eq!(hosts[1].username, "deploy");
    }

    #[test]
    fn config_roundtrip_excludes_ssh_imported_hosts_and_secrets() {
        let dir = std::env::temp_dir().join(format!("yare_cfg_test_{}", std::process::id()));
        let cfg_file = dir.join("config.toml");

        let mut cfg = YareConfig::default();
        cfg.hosts.push(HostProfile {
            name: "my-box".to_string(),
            host: "10.1.2.3".to_string(),
            port: 22,
            username: "dev".to_string(),
            default_dir: "/srv/app".to_string(),
            auth: AuthConfig::AskPassword,
            from_ssh_config: false,
        });
        cfg.hosts.push(HostProfile {
            name: "imported".to_string(),
            host: "10.1.2.4".to_string(),
            port: 22,
            username: "dev".to_string(),
            default_dir: String::new(),
            auth: AuthConfig::AskPassword,
            from_ssh_config: true,
        });

        config::save_config_to(&cfg_file, &cfg).unwrap();
        let raw = std::fs::read_to_string(&cfg_file).unwrap();
        assert!(!raw.contains("imported"));
        assert!(!raw.contains("password ="));

        let loaded = config::load_config_from(&cfg_file).unwrap();
        assert_eq!(loaded.hosts.len(), 1);
        assert_eq!(loaded.hosts[0].name, "my-box");

        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- In-process loopback SSH + SFTP + PTY integration test ---

    #[derive(Clone, Default)]
    struct MemFs {
        files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    }

    #[derive(Clone)]
    struct TestSshServer {
        fs: MemFs,
    }

    impl russh::server::Server for TestSshServer {
        type Handler = TestSshHandler;

        fn new_client(&mut self, _: Option<SocketAddr>) -> Self::Handler {
            TestSshHandler {
                channels: HashMap::new(),
                pty_channels: std::collections::HashSet::new(),
                fs: self.fs.clone(),
            }
        }
    }

    struct TestSshHandler {
        channels: HashMap<ChannelId, Channel<Msg>>,
        pty_channels: std::collections::HashSet<ChannelId>,
        fs: MemFs,
    }

    impl russh::server::Handler for TestSshHandler {
        type Error = anyhow::Error;

        async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
            if user == "tester" && password == "secret123" {
                Ok(Auth::Accept)
            } else {
                Ok(Auth::Reject {
                    proceed_with_methods: None,
                    partial_success: false,
                })
            }
        }

        async fn channel_open_session(
            &mut self,
            channel: Channel<Msg>,
            reply: russh::server::ChannelOpenHandle,
            _session: &mut Session,
        ) -> Result<(), Self::Error> {
            self.channels.insert(channel.id(), channel);
            reply.accept().await;
            Ok(())
        }

        async fn subsystem_request(
            &mut self,
            channel_id: ChannelId,
            name: &str,
            session: &mut Session,
        ) -> Result<(), Self::Error> {
            if name == "sftp"
                && let Some(channel) = self.channels.remove(&channel_id)
            {
                session.channel_success(channel_id)?;
                let handler = TestSftpHandler::new(self.fs.clone());
                tokio::spawn(async move {
                    russh_sftp::server::run(channel.into_stream(), handler).await;
                });
                return Ok(());
            }
            session.channel_failure(channel_id)?;
            Ok(())
        }

        async fn pty_request(
            &mut self,
            channel: ChannelId,
            _term: &str,
            _col_width: u32,
            _row_height: u32,
            _pix_width: u32,
            _pix_height: u32,
            _modes: &[(russh::Pty, u32)],
            session: &mut Session,
        ) -> Result<(), Self::Error> {
            self.pty_channels.insert(channel);
            session.channel_success(channel)?;
            Ok(())
        }

        async fn shell_request(
            &mut self,
            channel: ChannelId,
            session: &mut Session,
        ) -> Result<(), Self::Error> {
            session.channel_success(channel)?;
            session.data(channel, b"yare-test-shell$ ".as_slice())?;
            Ok(())
        }

        async fn data(
            &mut self,
            channel: ChannelId,
            data: &[u8],
            session: &mut Session,
        ) -> Result<(), Self::Error> {
            if self.pty_channels.contains(&channel) {
                // Echo PTY input back to verify full duplex PTY stream
                session.data(channel, data.to_vec())?;
            }
            Ok(())
        }

        async fn exec_request(
            &mut self,
            channel: ChannelId,
            data: &[u8],
            session: &mut Session,
        ) -> Result<(), Self::Error> {
            session.channel_success(channel)?;
            let cmd = String::from_utf8_lossy(data);
            let reply = format!("EXEC:{cmd}");
            session.data(channel, reply.into_bytes())?;
            session.exit_status_request(channel, 0)?;
            session.eof(channel)?;
            session.close(channel)?;
            Ok(())
        }
    }

    struct TestSftpHandler {
        fs: MemFs,
        dir_done: HashMap<String, bool>,
        open_handles: HashMap<String, (String, Vec<u8>, bool)>,
        next_id: u32,
    }

    impl TestSftpHandler {
        fn new(fs: MemFs) -> Self {
            Self {
                fs,
                dir_done: HashMap::new(),
                open_handles: HashMap::new(),
                next_id: 1,
            }
        }
    }

    impl russh_sftp::server::Handler for TestSftpHandler {
        type Error = StatusCode;

        fn unimplemented(&self) -> Self::Error {
            StatusCode::OpUnsupported
        }

        async fn init(
            &mut self,
            _version: u32,
            _extensions: HashMap<String, String>,
        ) -> Result<Version, Self::Error> {
            Ok(Version::new())
        }

        async fn realpath(&mut self, id: u32, _path: String) -> Result<Name, Self::Error> {
            Ok(Name {
                id,
                files: vec![File::dummy("/workspace")],
            })
        }

        async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, Self::Error> {
            self.dir_done.insert(path.clone(), false);
            Ok(Handle {
                id,
                handle: path.into(),
            })
        }

        async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
            let key = String::from_utf8_lossy(handle.as_ref()).into_owned();
            if *self.dir_done.get(&key).unwrap_or(&true) {
                return Err(StatusCode::Eof);
            }
            self.dir_done.insert(key, true);
            let files = self.fs.files.lock().await;
            let entries = files
                .iter()
                .map(|(path, bytes)| {
                    let name = path.rsplit('/').next().unwrap_or(path).to_string();
                    let mut attrs = FileAttributes::empty();
                    attrs.size = Some(bytes.len() as u64);
                    attrs.permissions = Some(0o100644);
                    File::new(name, attrs)
                })
                .collect();
            Ok(Name { id, files: entries })
        }

        async fn open(
            &mut self,
            id: u32,
            filename: String,
            pflags: OpenFlags,
            _attrs: FileAttributes,
        ) -> Result<Handle, Self::Error> {
            let mut files = self.fs.files.lock().await;
            let writable = pflags.contains(OpenFlags::WRITE) || pflags.contains(OpenFlags::CREATE);
            let buf = if pflags.contains(OpenFlags::TRUNCATE) {
                Vec::new()
            } else {
                files.get(&filename).cloned().unwrap_or_default()
            };
            if writable {
                files.entry(filename.clone()).or_default();
            }
            let h = format!("h{}", self.next_id);
            self.next_id += 1;
            self.open_handles.insert(h.clone(), (filename, buf, writable));
            Ok(Handle {
                id,
                handle: h.into(),
            })
        }

        async fn read(
            &mut self,
            id: u32,
            handle: SftpHandle,
            offset: u64,
            len: u32,
        ) -> Result<Data, Self::Error> {
            let key = String::from_utf8_lossy(handle.as_ref()).into_owned();
            let (_, buf, _) = self
                .open_handles
                .get(&key)
                .ok_or(StatusCode::NoSuchFile)?;
            let start = offset as usize;
            if start >= buf.len() {
                return Err(StatusCode::Eof);
            }
            let end = (start + len as usize).min(buf.len());
            Ok(Data {
                id,
                data: buf[start..end].to_vec(),
            })
        }

        async fn write(
            &mut self,
            id: u32,
            handle: SftpHandle,
            offset: u64,
            data: Vec<u8>,
        ) -> Result<Status, Self::Error> {
            let key = String::from_utf8_lossy(handle.as_ref()).into_owned();
            let entry = self
                .open_handles
                .get_mut(&key)
                .ok_or(StatusCode::NoSuchFile)?;
            let start = offset as usize;
            let end = start + data.len();
            if entry.1.len() < end {
                entry.1.resize(end, 0);
            }
            entry.1[start..end].copy_from_slice(&data);
            Ok(Status {
                id,
                status_code: StatusCode::Ok,
                error_message: "Ok".into(),
                language_tag: "en".into(),
            })
        }

        async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, Self::Error> {
            let key = String::from_utf8_lossy(handle.as_ref()).into_owned();
            if let Some((path, buf, writable)) = self.open_handles.remove(&key)
                && writable
            {
                self.fs.files.lock().await.insert(path, buf);
            }
            Ok(Status {
                id,
                status_code: StatusCode::Ok,
                error_message: "Ok".into(),
                language_tag: "en".into(),
            })
        }
    }

    #[tokio::test]
    async fn end_to_end_ssh_sftp_pty_and_exec() {
        let fs = MemFs::default();
        fs.files
            .lock()
            .await
            .insert("/workspace/hello.rs".to_string(), b"fn main() {}\n".to_vec());

        let mut server_cfg = russh::server::Config::default();
        let host_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        server_cfg.keys.push(host_key);
        server_cfg.auth_rejection_time = Duration::from_millis(50);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let mut server = TestSshServer { fs };
        let server_cfg = Arc::new(server_cfg);
        let server_task = tokio::spawn(async move {
            let _ = server.run_on_socket(server_cfg, &listener).await;
        });

        let profile = HostProfile {
            name: "local-test".into(),
            host: "127.0.0.1".into(),
            port: addr.port(),
            username: "tester".into(),
            default_dir: String::new(),
            auth: AuthConfig::AskPassword,
            from_ssh_config: false,
        };
        let creds = ConnectCredentials {
            password: Some("secret123".into()),
            key_passphrase: None,
        };
        let accept_all: HostKeyVerifier = Arc::new(|prompt| {
            let _ = prompt.responder.send(HostKeyDecision::AcceptOnce);
        });

        let backend = SshBackend::connect_with_options(&profile, &creds, Some(accept_all), false)
            .await
            .expect("SSH connect failed");

        assert_eq!(backend.connection_info().root_dir, "/workspace");

        // List directory
        let entries = backend.list_dir("/workspace").await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "hello.rs");

        // Pure in-memory read & write roundtrip
        let bytes = backend.read_file("/workspace/hello.rs").await.unwrap();
        assert_eq!(bytes, b"fn main() {}\n");

        backend
            .write_file("/workspace/hello.rs", b"fn main() { println!(\"yare\"); }\n")
            .await
            .unwrap();
        let updated = backend.read_file("/workspace/hello.rs").await.unwrap();
        assert_eq!(updated, b"fn main() { println!(\"yare\"); }\n");

        // Exec command
        let exec = backend.exec_command("echo hi", None).await.unwrap();
        assert_eq!(exec.exit_status, Some(0));
        assert!(String::from_utf8_lossy(&exec.stdout).contains("echo hi"));

        // Interactive PTY session
        let mut pty = backend.open_pty(80, 24, None).await.unwrap();
        pty.writer.write_bytes(b"ls -la\n".to_vec()).unwrap();
        let mut received = Vec::new();
        for _ in 0..4 {
            match tokio::time::timeout(Duration::from_secs(2), pty.events.recv()).await {
                Ok(Some(PtyEvent::Output(chunk))) => {
                    received.extend_from_slice(&chunk);
                    if String::from_utf8_lossy(&received).contains("ls -la") {
                        break;
                    }
                }
                _ => break,
            }
        }
        assert!(String::from_utf8_lossy(&received).contains("ls -la"));
        pty.writer.close();

        backend.disconnect().await.unwrap();
        server_task.abort();
    }
}
