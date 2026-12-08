//! Local Unix domain socket listener owned by the running `tu` client (ADR-011).

use std::path::{Path, PathBuf};

use shared::{Activity, PresenceIpcEvent};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Resolve the default local presence socket path (`$XDG_RUNTIME_DIR/tu/presence.sock` or temp fallback).
pub fn default_socket_path() -> PathBuf {
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR")
        && !runtime.is_empty()
    {
        return PathBuf::from(runtime).join("tu").join("presence.sock");
    }
    std::env::temp_dir().join("tu").join("presence.sock")
}

/// Owns the bound Unix socket path and removes it cleanly on drop.
pub struct PresenceIpcHandle {
    socket_path: PathBuf,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl PresenceIpcHandle {
    #[cfg(unix)]
    pub fn spawn(
        socket_path: PathBuf,
        activity_tx: mpsc::Sender<Activity>,
        shutdown: CancellationToken,
    ) -> std::io::Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        use tokio::io::{AsyncBufReadExt, BufReader};
        use tokio::net::UnixListener;

        if let Some(parent) = socket_path.parent() {
            std::fs::create_dir_all(parent)?;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
        if socket_path.exists() {
            let _ = std::fs::remove_file(&socket_path);
        }

        let listener = UnixListener::bind(&socket_path)?;
        let _ = std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600));

        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    accept_res = listener.accept() => {
                        let Ok((stream, _)) = accept_res else {
                            continue;
                        };
                        let tx = activity_tx.clone();
                        tokio::spawn(async move {
                            let mut reader = BufReader::new(stream);
                            let mut line = String::new();
                            if reader.read_line(&mut line).await.is_ok()
                                && let Ok(evt) = serde_json::from_str::<PresenceIpcEvent>(line.trim())
                            {
                                let _ = tx.send(evt.activity).await;
                            }
                        });
                    }
                }
            }
        });

        Ok(Self {
            socket_path,
            task: Some(task),
        })
    }

    #[cfg(not(unix))]
    pub fn spawn(
        socket_path: PathBuf,
        _activity_tx: mpsc::Sender<Activity>,
        _shutdown: CancellationToken,
    ) -> std::io::Result<Self> {
        Ok(Self {
            socket_path,
            task: None,
        })
    }

    pub fn path(&self) -> &Path {
        &self.socket_path
    }

    pub async fn shutdown(mut self) {
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

impl Drop for PresenceIpcHandle {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::hook::send_presence_ipc;

    #[tokio::test]
    async fn presence_ipc_receives_activity_from_hook() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sock = dir.path().join("presence.sock");
        let (tx, mut rx) = mpsc::channel(8);
        let shutdown = CancellationToken::new();

        let handle =
            PresenceIpcHandle::spawn(sock.clone(), tx, shutdown.clone()).expect("bind unix socket");

        let sock_for_sender = sock.clone();
        tokio::task::spawn_blocking(move || {
            send_presence_ipc(&sock_for_sender, Activity::Blocked).expect("send ipc");
        })
        .await
        .expect("sender task");

        let got = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("timeout")
            .expect("activity");
        assert_eq!(got, Activity::Blocked);

        shutdown.cancel();
        handle.shutdown().await;
        assert!(!sock.exists());
    }
}
