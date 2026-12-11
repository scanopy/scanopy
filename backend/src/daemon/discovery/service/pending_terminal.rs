//! The terminal update of a session the daemon exits over, kept on disk so the restarted daemon
//! can deliver it if the exiting one could not.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::base::{DaemonDiscoveryService, DiscoverySession};
use super::ops::DiscoveryOps;
use crate::daemon::discovery::types::base::DiscoverySessionUpdate;
use crate::server::daemons::r#impl::api::{DiscoveryUpdatePayload, ScannedEntityIds};

const FILE: &str = "pending_terminal.json";

/// How long one attempt to report a pending terminal update waits for the server.
const REPORT_TIMEOUT: Duration = Duration::from_secs(10);

fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

fn write(dir: &Path, payload: &DiscoveryUpdatePayload) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let json = serde_json::to_vec(payload)?;
    let temp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&temp, json)?;
    std::fs::rename(&temp, path(dir))?;
    Ok(())
}

/// The pending terminal update in `dir`, if there is one. An unreadable file is removed.
fn read(dir: &Path) -> Option<DiscoveryUpdatePayload> {
    let path = path(dir);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "Could not read the saved scan result");
            return None;
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(payload) => Some(payload),
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "Discarding an unreadable saved scan result");
            remove(dir);
            None
        }
    }
}

/// Remove the pending terminal update from `dir`, if there is one.
pub fn remove(dir: &Path) {
    let path = path(dir);
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "Could not remove the saved scan result")
        }
    }
}

impl DiscoveryOps {
    /// Save the terminal update to the pending file, then give DaemonPoll mode one bounded attempt
    /// to report it. Returns the update to keep as the terminal payload.
    pub(super) async fn persist_and_report(
        &self,
        session: &DiscoverySession,
        update: DiscoverySessionUpdate,
        scanned: ScannedEntityIds,
    ) -> DiscoveryUpdatePayload {
        let payload = self.wire_payload(session, update, Some(scanned));
        let dir = self.config_store.dir();
        if let Err(e) = write(dir, &payload) {
            tracing::error!(
                session_id = %payload.session_id,
                path = %path(dir).display(),
                error = %e,
                "Could not save the scan result for the restarted daemon to deliver"
            );
        }
        let Some(api_client) = &self.api_client else {
            return payload;
        };
        match tokio::time::timeout(
            REPORT_TIMEOUT,
            self.post_session_update(api_client, session, &payload),
        )
        .await
        {
            Ok(Ok(())) => remove(dir),
            Ok(Err(_)) | Err(_) => tracing::warn!(
                session_id = %payload.session_id,
                "The scan result did not reach the server; the restarted daemon will send it"
            ),
        }
        payload
    }
}

impl DaemonDiscoveryService {
    /// Deliver the terminal update an earlier process saved before it exited. ServerPoll mode
    /// keeps it as the terminal payload for the server's next poll. DaemonPoll mode sends it once.
    ///
    /// Call it before the DaemonPoll startup announcement: the server ends every session a
    /// restarted daemon held when it announces itself, and ignores a later report for one. So the
    /// file is removed after one attempt whatever its outcome.
    pub async fn deliver_pending_terminal(&self) {
        let dir = self.config_store.dir();
        let Some(payload) = read(dir) else {
            return;
        };
        let session_id = payload.session_id;
        match &self.api_client {
            None => {
                *self.terminal_payload.write().await = Some(payload);
                tracing::info!(
                    session_id = %session_id,
                    "Holding the scan result saved before the restart for the server's next poll"
                );
            }
            Some(api_client) => {
                let path = format!("/api/v1/discoveries/{session_id}/update");
                let sent = tokio::time::timeout(
                    REPORT_TIMEOUT,
                    api_client.post_no_data(&path, &payload, "Failed to report discovery update"),
                )
                .await;
                match sent {
                    Ok(Ok(())) => tracing::info!(
                        session_id = %session_id,
                        "Sent the scan result saved before the restart"
                    ),
                    Ok(Err(e)) => tracing::warn!(
                        session_id = %session_id,
                        error = %e,
                        "Could not send the scan result saved before the restart; the server records the scan as lost to the restart"
                    ),
                    Err(_) => tracing::warn!(
                        session_id = %session_id,
                        "Sending the scan result saved before the restart timed out; the server records the scan as lost to the restart"
                    ),
                }
            }
        }
        remove(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::discovery::buffer::EntityBuffer;
    use crate::daemon::discovery::types::base::DiscoveryPhase;
    use crate::daemon::shared::config::{AppConfig, ConfigStore};
    use crate::server::discovery::r#impl::types::DiscoveryType;
    use std::sync::Arc;
    use uuid::Uuid;

    /// A ServerPoll daemon restarted over a stuck scan serves the scan's saved result as its
    /// terminal payload, so the server's next poll records how it ended, and removes the file.
    #[tokio::test]
    async fn a_server_poll_daemon_serves_the_result_saved_before_its_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = DiscoveryUpdatePayload::new(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            DiscoveryType::default(),
            Some(Uuid::new_v4()),
        );
        saved.phase = DiscoveryPhase::Failed;
        write(dir.path(), &saved).unwrap();

        let config = Arc::new(ConfigStore::new(
            dir.path().join("config.json"),
            AppConfig::default(),
        ));
        let service = DaemonDiscoveryService::new(config, None, Arc::new(EntityBuffer::new()));
        service.deliver_pending_terminal().await;

        let terminal = service.terminal_payload.read().await.clone().unwrap();
        assert_eq!(terminal.session_id, saved.session_id);
        assert_eq!(terminal.phase, DiscoveryPhase::Failed);
        assert!(!path(dir.path()).exists());
    }
}
