//! The daemon install's last checks: before anything is installed, that the server will accept
//! the daemon; after the service starts, that the daemon is running and has connected. The
//! install reports success only once the daemon has connected, so the installer and the setup
//! wizard can't disagree about the outcome.

use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use semver::Version;
use serde::Deserialize;

use super::install::DaemonInstall;
use crate::installer::network::NetworkProblem;
use crate::installer::report::{DAEMON_CONNECTION_PROBLEM_FILE, InstallFailure, InstallStage};
use crate::installer::runner::{InstallContext, InstallStep, StepError};
use crate::server::daemons::r#impl::api::{DaemonInstallCheck, DaemonStartupRequest};
use crate::server::daemons::r#impl::base::DaemonOs;

pub const INSTALL_CHECK_PATH: &str = "/api/daemons/install-check";
/// How long the daemon gets to answer on its port after its service starts.
const START_WAIT: Duration = Duration::from_secs(60);
/// How long the daemon gets to connect to its server after it starts.
const CONNECT_WAIT: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_secs(3);
/// How much of the daemon's log a Start or Connect failure carries.
const LOG_TAIL_LINES: usize = 20;

/// What the server answered to the install check.
enum CheckAnswer {
    Check(DaemonInstallCheck),
    KeyRejected,
    /// The server didn't answer the check: unreachable, too old to have it, or erroring. The
    /// reachability step already warned about an unreachable server.
    NoAnswer,
}

#[derive(Deserialize)]
struct CheckResponse {
    data: Option<DaemonInstallCheck>,
}

async fn check(settings: &DaemonInstall) -> Option<CheckAnswer> {
    let request = settings.server_post(INSTALL_CHECK_PATH)?;
    let body = DaemonStartupRequest {
        daemon_version: Version::parse(env!("CARGO_PKG_VERSION")).ok()?,
        os: Some(DaemonOs::current()),
    };
    let answer = match request.json(&body).send().await {
        Ok(response)
            if matches!(
                response.status(),
                reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN
            ) =>
        {
            CheckAnswer::KeyRejected
        }
        Ok(response) if response.status().is_success() => {
            match response
                .json::<CheckResponse>()
                .await
                .ok()
                .and_then(|r| r.data)
            {
                Some(check) => CheckAnswer::Check(check),
                None => CheckAnswer::NoAnswer,
            }
        }
        _ => CheckAnswer::NoAnswer,
    };
    Some(answer)
}

fn refused(failure: InstallFailure) -> StepError {
    StepError::new(failure, "the server would refuse this daemon's connection")
}

/// The server accepts this daemon: its key, version and operating system. A ServerPoll daemon's
/// command names no server, so the check is skipped.
pub struct ServerAccepts;

#[async_trait]
impl InstallStep<DaemonInstall> for ServerAccepts {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking the server accepts this daemon"
    }
    async fn run(&self, ctx: &mut InstallContext<DaemonInstall>) -> Result<(), StepError> {
        match check(&ctx.settings).await {
            Some(CheckAnswer::Check(DaemonInstallCheck {
                refusal: Some(failure),
                ..
            })) => Err(refused(failure)),
            Some(CheckAnswer::KeyRejected) if ctx.settings.args.daemon_api_key.is_none() => {
                Err(StepError::new(
                    InstallFailure::KeyRejected,
                    "the server doesn't accept the key this daemon has. The daemon keeps its settings",
                ))
            }
            Some(CheckAnswer::KeyRejected) => Err(refused(InstallFailure::KeyRejected)),
            _ => Ok(()),
        }
    }
}

/// The started service answers on the daemon's port.
pub struct DaemonStarts;

#[async_trait]
impl InstallStep<DaemonInstall> for DaemonStarts {
    fn stage(&self) -> InstallStage {
        InstallStage::Start
    }
    fn describe(&self) -> &'static str {
        "Waiting for the daemon to start"
    }
    async fn run(&self, ctx: &mut InstallContext<DaemonInstall>) -> Result<(), StepError> {
        if ctx.settings.no_service {
            return Ok(());
        }
        let url = format!("http://127.0.0.1:{}/api/health", ctx.settings.daemon_port());
        let client = crate::server::shared::outbound::local_client()
            .timeout(POLL)
            .build()
            .map_err(|e| StepError::new(InstallFailure::Crashed, e))?;
        let deadline = tokio::time::Instant::now() + START_WAIT;
        loop {
            if client
                .get(&url)
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
            {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(StepError::new(
                    InstallFailure::Crashed,
                    with_log_tail(
                        format!(
                            "the daemon didn't answer on port {} within {} seconds",
                            ctx.settings.daemon_port(),
                            START_WAIT.as_secs()
                        ),
                        &ctx.settings.spec().log_file,
                        ctx.settings.log_start,
                    ),
                ));
            }
            tokio::time::sleep(POLL).await;
        }
    }
}

/// The daemon has connected to its server. A ServerPoll daemon's server dials it instead, which
/// its own step waits for.
pub struct DaemonConnects;

#[async_trait]
impl InstallStep<DaemonInstall> for DaemonConnects {
    fn stage(&self) -> InstallStage {
        InstallStage::Connect
    }
    fn describe(&self) -> &'static str {
        "Waiting for the daemon to connect to the server"
    }
    async fn run(&self, ctx: &mut InstallContext<DaemonInstall>) -> Result<(), StepError> {
        if ctx.settings.no_service {
            return Ok(());
        }
        let deadline = tokio::time::Instant::now() + CONNECT_WAIT;
        // A ServerPoll daemon marks its install report connected when the server first reaches it.
        if let Some(port_report) = ctx.settings.port_report.clone()
            && port_report.is_targeted()
        {
            loop {
                if port_report.server_reached() {
                    return Ok(());
                }
                if tokio::time::Instant::now() >= deadline {
                    let port = ctx.settings.daemon_port();
                    return Err(StepError::new(
                        InstallFailure::ServerCantReach,
                        format!(
                            "the server didn't reach the daemon on port {port} within {} minutes. Allow the server through this host's firewall to port {port}, and check the daemon URL the server dials.",
                            CONNECT_WAIT.as_secs() / 60
                        ),
                    ));
                }
                tokio::time::sleep(POLL).await;
            }
        }
        loop {
            match check(&ctx.settings).await {
                None => return Ok(()),
                Some(CheckAnswer::Check(DaemonInstallCheck {
                    refusal: Some(failure),
                    ..
                })) => return Err(refused(failure)),
                Some(CheckAnswer::Check(DaemonInstallCheck {
                    connected: true, ..
                })) => return Ok(()),
                Some(CheckAnswer::KeyRejected) => {
                    return Err(refused(InstallFailure::KeyRejected));
                }
                Some(_) => {}
            }
            if tokio::time::Instant::now() >= deadline {
                let spec = ctx.settings.spec();
                return Err(connect_timed_out(
                    recorded_problem(&spec.config_dir),
                    &spec.config_dir,
                    &spec.log_file,
                    ctx.settings.log_start,
                ));
            }
            tokio::time::sleep(POLL).await;
        }
    }
}

/// The connection problem the daemon recorded on its last failed attempt, if any. An older daemon
/// records none.
fn recorded_problem(config_dir: &Path) -> Option<NetworkProblem> {
    let bytes = std::fs::read(config_dir.join(DAEMON_CONNECTION_PROBLEM_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The failure for a daemon that didn't connect in time: named by the problem it recorded, or the
/// plain timeout when it recorded none.
fn connect_timed_out(
    problem: Option<NetworkProblem>,
    config_dir: &Path,
    log_file: &Path,
    log_start: u64,
) -> StepError {
    let minutes = CONNECT_WAIT.as_secs() / 60;
    // The service is registered by now, and a daemon that was here before runs with this command's
    // settings.
    let saved = format!(
        "The settings are saved in {}, and the daemon keeps trying to connect with them",
        config_dir.join("config.json").display()
    );
    match problem {
        Some(problem) => StepError::new(
            InstallFailure::DaemonCantReach(problem),
            with_log_tail(
                format!(
                    "the daemon couldn't reach the server within {minutes} minutes: {}. {saved}",
                    problem.cause("the server", "this host")
                ),
                log_file,
                log_start,
            ),
        ),
        None => StepError::new(
            InstallFailure::ConnectTimeout,
            with_log_tail(
                format!(
                    "the daemon didn't connect to the server within {minutes} minutes. {saved}"
                ),
                log_file,
                log_start,
            ),
        ),
    }
}

/// `detail`, followed by the last lines the daemon wrote to its log since this install started it
/// (`log_start` bytes in), which say why it stopped. An earlier install's lines are left out.
fn with_log_tail(detail: String, log_file: &Path, log_start: u64) -> String {
    if !log_file.exists() {
        return format!("{detail}; its log is at {}", log_file.display());
    }
    match crate::installer::diagnostics::log_since(log_file, log_start, LOG_TAIL_LINES) {
        Some(tail) => format!("{detail}. The end of {}:\n{tail}", log_file.display()),
        None => format!(
            "{detail}. It wrote nothing to {} after it started",
            log_file.display()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::shared::api_client::record_connection_problem;

    /// A log kept from an earlier install holds that install's lines, which say nothing about this
    /// start, so a failure shows only what came after this install started the service.
    #[test]
    fn a_failure_shows_only_the_log_written_since_this_start() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("daemon.log");
        std::fs::write(&log, "earlier install rejected\n").unwrap();
        let start = std::fs::metadata(&log).unwrap().len();

        let silent = with_log_tail("stopped".into(), &log, start);
        assert!(!silent.contains("earlier install"), "{silent}");

        std::fs::write(&log, "earlier install rejected\nthis start panicked\n").unwrap();
        let tail = with_log_tail("stopped".into(), &log, start);
        assert!(tail.contains("this start panicked"), "{tail}");
        assert!(!tail.contains("earlier install"), "{tail}");
    }

    /// What the daemon records on a failed attempt is what the Connect step names when the wait
    /// runs out, and a cleared or never-written record leaves the plain timeout.
    #[test]
    fn the_connect_step_names_the_problem_the_daemon_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("daemon.log");
        let failure = |dir: &Path| connect_timed_out(recorded_problem(dir), dir, &log, 0).failure;

        assert_eq!(failure(dir.path()), InstallFailure::ConnectTimeout);
        for problem in <NetworkProblem as strum::IntoEnumIterator>::iter() {
            record_connection_problem(dir.path(), Some(problem));
            assert_eq!(
                failure(dir.path()),
                InstallFailure::DaemonCantReach(problem)
            );
        }
        record_connection_problem(dir.path(), None);
        assert_eq!(failure(dir.path()), InstallFailure::ConnectTimeout);
    }
}
