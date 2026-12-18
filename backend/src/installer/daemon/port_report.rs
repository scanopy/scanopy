//! A ServerPoll install's reports, offered on the daemon's port for the server to collect.
//!
//! The server dials a ServerPoll daemon, so its install can't send the server anything. Until the
//! daemon starts, the installer holds the daemon's port and answers the server's install-report
//! poll with the latest report, to requests carrying the daemon's key. From the service step on,
//! the daemon holds the port, and the report goes to a file in its config folder that the daemon
//! serves on the same path.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::{Json, Router, extract::State, http::HeaderMap, routing::get};

use crate::installer::report::{
    DAEMON_INSTALL_REPORT_FILE, DAEMON_INSTALL_REPORT_PATH, InstallOutcome, InstallReportRequest,
    InstallStage,
};
use crate::installer::runner::Reporter;
use crate::server::shared::api_key_common::hash_api_key;
use crate::server::shared::types::api::{ApiError, ApiResponse, ApiResult};

/// How long a failed install waits for the server to collect its report.
const COLLECT_WAIT: Duration = Duration::from_secs(120);

pub struct PortReport {
    key_hash: String,
    shared: Arc<Mutex<Shared>>,
    serving: tokio::sync::Mutex<Option<Serving>>,
}

/// What the responder and the installer both read.
#[derive(Default)]
struct Shared {
    /// The daemon's port: the command's --daemon-port from the start, then the resolved one.
    port: Option<u16>,
    /// The daemon's config folder, once the command is resolved as a ServerPoll install.
    config_dir: Option<PathBuf>,
    latest: Option<InstallReportRequest>,
    /// The server has fetched the latest report.
    collected: bool,
    /// The installer has handed the port to the daemon.
    released: bool,
}

struct Serving {
    shutdown: tokio::sync::oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

impl PortReport {
    pub fn new(key: &str) -> Self {
        Self {
            key_hash: hash_api_key(key),
            shared: Arc::default(),
            serving: tokio::sync::Mutex::new(None),
        }
    }

    /// Offer reports on the port the command names, before anything is resolved, so a failure in
    /// the first checks (not run as administrator) still reaches the server.
    pub fn offer_port(&self, port: u16) {
        self.shared.lock().expect("lock").port = Some(port);
    }

    /// Offer reports on `port`, and later in `config_dir`. Until this or `offer_port` is called,
    /// reports stay in this terminal.
    pub fn target(&self, port: u16, config_dir: PathBuf) {
        let mut shared = self.shared.lock().expect("lock");
        shared.port = Some(port);
        shared.config_dir = Some(config_dir);
    }

    /// Whether the command resolved as a ServerPoll install.
    pub fn is_targeted(&self) -> bool {
        self.shared.lock().expect("lock").config_dir.is_some()
    }

    /// The report the daemon's file holds, which the daemon replaces with Connect when the server
    /// first reaches it.
    pub fn file_report(&self) -> Option<InstallReportRequest> {
        let path = self.file_path()?;
        let bytes = std::fs::read(path).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Whether the server has reached the daemon. Only the daemon writes Connect reached: the
    /// install writes Connect running when its wait starts, which says nothing about the server.
    pub fn server_reached(&self) -> bool {
        self.file_report().is_some_and(|r| {
            r.stage == InstallStage::Connect && r.outcome == InstallOutcome::Reached
        })
    }

    fn file_path(&self) -> Option<PathBuf> {
        let shared = self.shared.lock().expect("lock");
        shared
            .config_dir
            .as_ref()
            .map(|dir| dir.join(DAEMON_INSTALL_REPORT_FILE))
    }

    /// Hand the port to the daemon: stop answering on it, and move the latest report to the file
    /// the daemon serves.
    pub async fn release(&self) {
        if let Some(serving) = self.serving.lock().await.take() {
            let _ = serving.shutdown.send(());
            let _ = serving.task.await;
        }
        let latest = {
            let mut shared = self.shared.lock().expect("lock");
            shared.released = true;
            shared.latest
        };
        // With install reports paused nothing reports, so there is no latest report. The file is
        // still left, as Connect running: the daemon flips it to reached when the server first
        // reaches it, and the install's Connect step reads that on this host.
        self.write_file(latest.unwrap_or(InstallReportRequest {
            stage: InstallStage::Connect,
            outcome: InstallOutcome::Running,
        }));
    }

    /// After a failure the installer still holds the port: keep answering until the server has
    /// collected the failure, for up to two minutes or until Ctrl-C.
    pub async fn wait_for_collection(&self) {
        let pending = |shared: &Shared| {
            !shared.released
                && !shared.collected
                && matches!(
                    shared.latest,
                    Some(InstallReportRequest {
                        outcome: InstallOutcome::Failed(_),
                        ..
                    })
                )
        };
        if self.serving.lock().await.is_none() || !pending(&self.shared.lock().expect("lock")) {
            return;
        }
        println!("Waiting for the server to collect this report. Press Ctrl-C to skip.");
        let deadline = tokio::time::Instant::now() + COLLECT_WAIT;
        loop {
            if !pending(&self.shared.lock().expect("lock"))
                || tokio::time::Instant::now() >= deadline
            {
                break;
            }
            tokio::select! {
                _ = tokio::signal::ctrl_c() => break,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }
        self.release().await;
    }

    fn write_file(&self, report: InstallReportRequest) {
        let Some(path) = self.file_path() else {
            return;
        };
        // A failure before the install creates the config folder still has a report to keep.
        let written = serde_json::to_vec(&report)
            .map_err(std::io::Error::from)
            .and_then(|bytes| {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::write(&path, bytes)
            });
        if let Err(e) = written {
            println!("    Couldn't save this step's report for the server ({e}).");
        }
    }

    /// Start answering on the daemon's port, if the command is resolved and the port is free.
    /// A busy port keeps the report in this terminal: the port check has already said why.
    /// Before the command resolves, only a failure is served: holding the port any earlier would
    /// fail the install's own check that the port is free.
    async fn serve(&self) {
        let mut serving = self.serving.lock().await;
        let port = {
            let shared = self.shared.lock().expect("lock");
            let failed = matches!(
                shared.latest,
                Some(InstallReportRequest {
                    outcome: InstallOutcome::Failed(_),
                    ..
                })
            );
            match (shared.port, shared.released) {
                (Some(port), false) if shared.config_dir.is_some() || failed => port,
                _ => return,
            }
        };
        if serving.is_some() {
            return;
        }
        let Ok(listener) = tokio::net::TcpListener::bind(("0.0.0.0", port)).await else {
            return;
        };
        let app = Router::new()
            .route(DAEMON_INSTALL_REPORT_PATH, get(answer))
            .with_state(Responder {
                key_hash: self.key_hash.clone(),
                shared: self.shared.clone(),
            });
        let (shutdown, stop) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = stop.await;
                })
                .await;
        });
        *serving = Some(Serving { shutdown, task });
    }
}

#[derive(Clone)]
struct Responder {
    key_hash: String,
    shared: Arc<Mutex<Shared>>,
}

/// The latest report, to the server presenting the daemon's key.
async fn answer(
    State(responder): State<Responder>,
    headers: HeaderMap,
) -> ApiResult<Json<ApiResponse<InstallReportRequest>>> {
    if !authorized(&headers, &responder.key_hash) {
        return Err(ApiError::unauthorized("Invalid API key".to_string()));
    }
    let mut shared = responder.shared.lock().expect("lock");
    let report = shared
        .latest
        .ok_or_else(|| ApiError::not_found("No install report yet".to_string()))?;
    shared.collected = true;
    Ok(Json(ApiResponse::success(report)))
}

fn authorized(headers: &HeaderMap, key_hash: &str) -> bool {
    headers
        .get("Authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|token| hash_api_key(token) == key_hash)
}

/// Reports through the port while the installer holds it, then through the daemon's file.
pub struct PortReporter(pub Arc<PortReport>);

#[async_trait]
impl Reporter for PortReporter {
    async fn report(&self, report: InstallReportRequest) {
        let released = {
            let mut shared = self.0.shared.lock().expect("lock");
            shared.latest = Some(report);
            shared.collected = false;
            shared.released
        };
        if released {
            self.0.write_file(report);
        } else {
            self.0.serve().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_daemons_key_gets_the_report() {
        let key_hash = hash_api_key("daemon-key");
        let mut headers = HeaderMap::new();
        assert!(!authorized(&headers, &key_hash));
        headers.insert("Authorization", "Bearer another-key".parse().unwrap());
        assert!(!authorized(&headers, &key_hash));
        headers.insert("Authorization", "Bearer daemon-key".parse().unwrap());
        assert!(authorized(&headers, &key_hash));
    }

    #[tokio::test]
    async fn a_failure_before_the_command_resolves_is_served_on_the_offered_port() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let port_report = Arc::new(PortReport::new("daemon-key"));
        port_report.offer_port(port);
        // A running report before the command resolves leaves the port free for the port check.
        let running = InstallReportRequest {
            stage: InstallStage::Preflight,
            outcome: InstallOutcome::Running,
        };
        PortReporter(port_report.clone()).report(running).await;
        assert!(!crate::installer::preflight::port_in_use(port));

        let failed = InstallReportRequest {
            stage: InstallStage::Preflight,
            outcome: InstallOutcome::Failed(crate::installer::report::InstallFailure::NotElevated),
        };
        PortReporter(port_report.clone()).report(failed).await;

        let response = crate::server::shared::outbound::local_client()
            .build()
            .unwrap()
            .get(format!(
                "http://127.0.0.1:{port}{DAEMON_INSTALL_REPORT_PATH}"
            ))
            .bearer_auth("daemon-key")
            .send()
            .await
            .unwrap();
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(body["data"], serde_json::to_value(failed).unwrap());
        assert!(!port_report.is_targeted());
        port_report.release().await;
    }

    #[test]
    fn the_install_s_own_connect_report_is_not_the_server_reaching_the_daemon() {
        let dir = tempfile::tempdir().unwrap();
        let port_report = PortReport::new("daemon-key");
        port_report.target(60073, dir.path().to_path_buf());
        let write = |outcome| {
            let report = InstallReportRequest {
                stage: InstallStage::Connect,
                outcome,
            };
            std::fs::write(
                dir.path().join(DAEMON_INSTALL_REPORT_FILE),
                serde_json::to_vec(&report).unwrap(),
            )
            .unwrap();
        };
        assert!(!port_report.server_reached());
        write(InstallOutcome::Running);
        assert!(!port_report.server_reached());
        write(InstallOutcome::Reached);
        assert!(port_report.server_reached());
    }
}
