//! Runs an install as an ordered list of steps, and reports how far it got.
//!
//! Each step names the [`InstallStage`] it belongs to and returns a coded [`InstallFailure`]
//! when it fails, so a failure can't go unclassified and can't skip its report. The runner prints
//! a line per step, reports a stage as reached once its last step passes, and stops at the first
//! blocking failure.

use std::fmt::Display;

use async_trait::async_trait;

use crate::installer::report::{
    InstallFailure, InstallOutcome, InstallReportRequest, InstallStage, InstallTarget,
};

/// A step failed. `failure` is what gets reported; `detail` is the underlying error, printed on
/// this host's terminal only and never sent anywhere.
#[derive(Debug)]
pub struct StepError {
    pub failure: InstallFailure,
    pub detail: String,
    /// A local problem stops the install. A remote that doesn't answer only warns: it can come
    /// back, and the install has nowhere to report it anyway.
    pub blocking: bool,
}

impl StepError {
    pub fn new(failure: InstallFailure, detail: impl Display) -> Self {
        Self {
            failure,
            detail: detail.to_string(),
            blocking: true,
        }
    }

    pub fn warning(failure: InstallFailure, detail: impl Display) -> Self {
        Self {
            failure,
            detail: detail.to_string(),
            blocking: false,
        }
    }
}

impl Display for StepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.detail)
    }
}

impl std::error::Error for StepError {}

/// Classify any error as `failure`, keeping its text for the terminal.
pub trait StepResultExt<T> {
    fn or_fail(self, failure: InstallFailure) -> Result<T, StepError>;
}

impl<T, E: Display> StepResultExt<T> for Result<T, E> {
    fn or_fail(self, failure: InstallFailure) -> Result<T, StepError> {
        self.map_err(|e| StepError::new(failure, e))
    }
}

/// Where an install's reports go: the daemon's server, or Scanopy Cloud for a server.
#[async_trait]
pub trait Reporter: Send + Sync {
    /// Send one report. Best effort: an unreachable destination is printed, never fatal.
    async fn report(&self, report: InstallReportRequest);
}

/// The host an install runs on.
#[derive(Debug, Clone)]
pub struct Platform {
    pub elevated: bool,
    /// A terminal is attached, so the install can ask a question.
    pub interactive: bool,
}

impl Platform {
    pub fn current() -> Self {
        use std::io::IsTerminal;
        Self {
            elevated: crate::installer::service_manager::is_elevated(),
            interactive: std::io::stdin().is_terminal(),
        }
    }
}

/// What an install's steps read and fill in. `S` is the target's own settings, so a server step
/// can't read daemon settings or the other way round.
pub struct InstallContext<S> {
    pub settings: S,
    pub platform: Platform,
    pub reporter: Option<Box<dyn Reporter>>,
}

/// One step of an install.
#[async_trait]
pub trait InstallStep<S: Send>: Send + Sync {
    fn stage(&self) -> InstallStage;
    /// What the step does, printed before it runs ("Checking for Docker").
    fn describe(&self) -> &'static str;
    async fn run(&self, ctx: &mut InstallContext<S>) -> Result<(), StepError>;
}

/// The ordered steps of one target's install.
pub struct Install<S> {
    pub target: InstallTarget,
    pub steps: Vec<Box<dyn InstallStep<S>>>,
}

impl<S: Send> Install<S> {
    /// Run every step in order. Reports a stage once its last step passes, reports the first
    /// blocking failure, and returns it. Non-blocking failures print a warning and continue.
    pub async fn run(&self, ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        for (index, step) in self.steps.iter().enumerate() {
            println!("==> {}", step.describe());
            match step.run(ctx).await {
                Ok(()) => {
                    let stage_ends = self
                        .steps
                        .get(index + 1)
                        .is_none_or(|next| next.stage() != step.stage());
                    if stage_ends {
                        send(ctx, step.stage(), InstallOutcome::Reached).await;
                    }
                }
                Err(err) if !err.blocking => {
                    println!("    Warning: {}", warning_line(&err));
                }
                Err(err) => {
                    eprintln!("    Failed: {}", failure_line(&err));
                    send(
                        ctx,
                        err.failure.stage(),
                        InstallOutcome::Failed(err.failure),
                    )
                    .await;
                    return Err(err);
                }
            }
        }
        Ok(())
    }
}

/// Stops an install's reports once their destination can't be reached. Without it each later step
/// waits out the connect timeout again, which a dropped port makes 10 seconds a step.
#[derive(Debug, Default)]
pub struct ReportGate {
    unreachable: std::sync::atomic::AtomicBool,
}

impl ReportGate {
    /// The destination didn't answer an earlier report, so this one isn't sent.
    pub fn closed(&self) -> bool {
        self.unreachable.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Record one send to `destination`: the status it answered, or `None` when it didn't answer.
    pub fn record(&self, status: Option<reqwest::StatusCode>, destination: &str) {
        match status {
            Some(status) if status.is_success() => {}
            Some(status) => {
                println!("    Couldn't send this step's report to {destination} ({status}).")
            }
            None => {
                self.unreachable
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                println!(
                    "    Can't reach {destination}, so this install won't report its remaining steps."
                );
            }
        }
    }
}

async fn send<S>(ctx: &InstallContext<S>, stage: InstallStage, outcome: InstallOutcome) {
    if let Some(reporter) = &ctx.reporter {
        reporter
            .report(InstallReportRequest { stage, outcome })
            .await;
    }
}

pub(crate) fn failure_line(err: &StepError) -> String {
    use crate::server::shared::types::metadata::TypeMetadataProvider;
    format!(
        "{} ({}). {}\n    Details: {}\n    Help: {}",
        err.failure.name(),
        <&'static str>::from(err.failure),
        err.failure.description(),
        err.detail,
        err.failure.docs_url()
    )
}

fn warning_line(err: &StepError) -> String {
    use crate::server::shared::types::metadata::TypeMetadataProvider;
    format!("{}: {}", err.failure.name(), err.detail)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn reports_stop_once_the_destination_does_not_answer_but_not_on_an_error_status() {
        let gate = ReportGate::default();
        gate.record(Some(reqwest::StatusCode::OK), "the server");
        gate.record(
            Some(reqwest::StatusCode::INTERNAL_SERVER_ERROR),
            "the server",
        );
        assert!(!gate.closed());
        gate.record(None, "the server");
        assert!(gate.closed());
    }

    struct Recorder(Arc<Mutex<Vec<InstallReportRequest>>>);

    #[async_trait]
    impl Reporter for Recorder {
        async fn report(&self, report: InstallReportRequest) {
            self.0.lock().unwrap().push(report);
        }
    }

    struct Step {
        stage: InstallStage,
        result: fn() -> Result<(), StepError>,
    }

    #[async_trait]
    impl InstallStep<Vec<InstallStage>> for Step {
        fn stage(&self) -> InstallStage {
            self.stage
        }
        fn describe(&self) -> &'static str {
            "test step"
        }
        async fn run(&self, ctx: &mut InstallContext<Vec<InstallStage>>) -> Result<(), StepError> {
            ctx.settings.push(self.stage);
            (self.result)()
        }
    }

    fn step(
        stage: InstallStage,
        result: fn() -> Result<(), StepError>,
    ) -> Box<dyn InstallStep<Vec<InstallStage>>> {
        Box::new(Step { stage, result })
    }

    fn context(
        reports: &Arc<Mutex<Vec<InstallReportRequest>>>,
    ) -> InstallContext<Vec<InstallStage>> {
        InstallContext {
            settings: Vec::new(),
            platform: Platform {
                elevated: true,
                interactive: false,
            },
            reporter: Some(Box::new(Recorder(reports.clone()))),
        }
    }

    #[tokio::test]
    async fn a_stage_is_reported_once_its_last_step_passes() {
        let reports = Arc::new(Mutex::new(Vec::new()));
        let mut ctx = context(&reports);
        let install = Install {
            target: InstallTarget::Daemon,
            steps: vec![
                step(InstallStage::Preflight, || Ok(())),
                step(InstallStage::Preflight, || Ok(())),
                step(InstallStage::Place, || Ok(())),
            ],
        };
        install.run(&mut ctx).await.unwrap();
        let stages: Vec<_> = reports.lock().unwrap().iter().map(|r| r.stage).collect();
        assert_eq!(stages, vec![InstallStage::Preflight, InstallStage::Place]);
    }

    #[tokio::test]
    async fn the_first_blocking_failure_stops_the_install_and_is_reported() {
        let reports = Arc::new(Mutex::new(Vec::new()));
        let mut ctx = context(&reports);
        let install = Install {
            target: InstallTarget::Daemon,
            steps: vec![
                step(InstallStage::Preflight, || Ok(())),
                step(InstallStage::Place, || {
                    Err(StepError::new(InstallFailure::WriteFailed, "disk full"))
                }),
                step(InstallStage::Service, || Ok(())),
            ],
        };
        let err = install.run(&mut ctx).await.unwrap_err();
        assert_eq!(err.failure, InstallFailure::WriteFailed);
        assert_eq!(
            ctx.settings,
            vec![InstallStage::Preflight, InstallStage::Place],
            "the step after the failure must not run"
        );
        let last = *reports.lock().unwrap().last().unwrap();
        assert_eq!(
            last.outcome,
            InstallOutcome::Failed(InstallFailure::WriteFailed)
        );
    }

    #[tokio::test]
    async fn a_warning_continues_without_a_failure_report() {
        let reports = Arc::new(Mutex::new(Vec::new()));
        let mut ctx = context(&reports);
        let install = Install {
            target: InstallTarget::Daemon,
            steps: vec![
                step(InstallStage::Preflight, || {
                    Err(StepError::warning(
                        InstallFailure::Unreachable(crate::installer::network::NetworkProblem::Dns),
                        "no such host",
                    ))
                }),
                step(InstallStage::Place, || Ok(())),
            ],
        };
        install.run(&mut ctx).await.unwrap();
        assert!(
            reports
                .lock()
                .unwrap()
                .iter()
                .all(|r| r.outcome == InstallOutcome::Reached)
        );
    }
}
