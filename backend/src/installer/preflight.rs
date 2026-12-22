//! Checks an install runs before it writes anything. The daemon and the server share them.
//!
//! A local blocker (no elevation, a taken port, no service manager, no usable Docker) stops the
//! install with a coded failure. A remote that doesn't answer only warns: it can come back on its
//! own, and the daemon retries until it does.

use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::Duration;

use async_trait::async_trait;

use crate::daemon::utils::host_os::running_os_version;
use crate::installer::network::{NetworkProblem, error_chain};
use crate::installer::report::{InstallFailure, InstallStage, InstallTarget};
use crate::installer::runner::{InstallContext, InstallStep, StepError};
use crate::server::daemons::r#impl::base::DaemonOs;
use crate::server::license::install_artifacts::ServerArch;

/// The install runs as root or Administrator.
pub struct Elevated;

#[async_trait]
impl<S: Send> InstallStep<S> for Elevated {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking for administrator rights"
    }
    async fn run(&self, ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        if ctx.platform.elevated {
            return Ok(());
        }
        Err(StepError::new(
            InstallFailure::NotElevated,
            crate::installer::service_manager::elevation_hint(),
        ))
    }
}

/// The host has the service manager the install registers with.
pub struct ServiceManagerPresent;

#[async_trait]
impl<S: Send> InstallStep<S> for ServiceManagerPresent {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking for the system service manager"
    }
    async fn run(&self, _ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        if crate::installer::service_manager::service_manager_present() {
            return Ok(());
        }
        Err(StepError::new(
            InstallFailure::ServiceManagerMissing,
            "no systemd, launchd, rc.d or Windows service manager found",
        ))
    }
}

/// Whether a process already listens on `port`. Binding succeeds only on a free port.
pub fn port_in_use(port: u16) -> bool {
    TcpListener::bind(("0.0.0.0", port)).is_err()
}

/// No other process listens on the port the installed process will bind.
pub struct PortFree<F> {
    /// Reads the port from the context, after earlier steps settle it.
    pub port: F,
}

#[async_trait]
impl<S: Send, F: Fn(&S) -> u16 + Send + Sync> InstallStep<S> for PortFree<F> {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking the port is free"
    }
    async fn run(&self, ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        let port = (self.port)(&ctx.settings);
        if port_in_use(port) {
            return Err(StepError::new(
                InstallFailure::PortInUse,
                format!("another process listens on port {port}"),
            ));
        }
        Ok(())
    }
}

/// The host runs at least the oldest OS release Scanopy supports for this install. Warns and
/// continues below it: an older release may still work, and the user decides.
pub struct OsVersionSupported {
    pub target: InstallTarget,
}

#[async_trait]
impl<S: Send> InstallStep<S> for OsVersionSupported {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking the operating system version"
    }
    async fn run(&self, _ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        let os = DaemonOs::current();
        let Some(floor) =
            ServerArch::current().and_then(|arch| os.minimum_version(arch, self.target))
        else {
            return Ok(());
        };
        let Some(running) = running_os_version() else {
            println!(
                "    Couldn't read this host's OS version. Scanopy supports {} or later.",
                os.release_name(self.target, &floor)
            );
            return Ok(());
        };
        match below_minimum(os, self.target, &running, &floor) {
            Some(detail) => Err(StepError::warning(InstallFailure::OsBelowMinimum, detail)),
            None => Ok(()),
        }
    }
}

/// Why `running` is below the `target` floor on `os`, naming both, or `None` when it isn't.
fn below_minimum(
    os: DaemonOs,
    target: InstallTarget,
    running: &semver::Version,
    floor: &semver::Version,
) -> Option<String> {
    (running < floor).then(|| {
        format!(
            "this host runs {} {running}, and Scanopy supports {} or later. The install continues.",
            os.version_subject(),
            os.release_name(target, floor)
        )
    })
}

/// What `docker` and `docker compose` answered on this host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockerState {
    Ready,
    Missing,
    ComposeMissing,
    NoPermission,
}

impl DockerState {
    /// Docker, the Compose v2 plugin and access to the Docker socket.
    pub fn probe() -> Self {
        Self::probe_with(std::path::Path::new("docker"), true)
    }

    /// `docker` at `program`, and access to its socket, without Compose: for pulling and saving
    /// images.
    pub fn probe_engine(program: &std::path::Path) -> Self {
        Self::probe_with(program, false)
    }

    fn probe_with(program: &std::path::Path, compose: bool) -> Self {
        let ok = |args: &[&str]| {
            Command::new(program)
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
        };
        match ok(&["--version"]) {
            Err(_) | Ok(false) => return Self::Missing,
            Ok(true) => {}
        }
        if compose && !matches!(ok(&["compose", "version"]), Ok(true)) {
            return Self::ComposeMissing;
        }
        // `docker info` talks to the daemon over its socket, so it fails without access to it.
        if !matches!(ok(&["info"]), Ok(true)) {
            return Self::NoPermission;
        }
        Self::Ready
    }

    pub fn failure(self) -> Option<InstallFailure> {
        match self {
            Self::Ready => None,
            Self::Missing => Some(InstallFailure::DockerMissing),
            Self::ComposeMissing => Some(InstallFailure::ComposeMissing),
            Self::NoPermission => Some(InstallFailure::DockerPermission),
        }
    }
}

/// Docker, the Compose v2 plugin and access to the Docker socket.
pub struct DockerReady;

#[async_trait]
impl<S: Send> InstallStep<S> for DockerReady {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking Docker and Docker Compose"
    }
    async fn run(&self, _ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        match DockerState::probe().failure() {
            None => Ok(()),
            Some(failure) => Err(StepError::new(
                failure,
                "`docker`, `docker compose version` or `docker info` failed",
            )),
        }
    }
}

/// How far apart this host's clock and a remote's `Date` header can be before TLS certificates
/// and signed tokens start failing.
const MAX_CLOCK_SKEW: Duration = Duration::from_secs(300);

/// The remote the install depends on answers: DNS, TCP, TLS and the clock. Warns and continues
/// when it doesn't, since the remote can come back and the daemon retries.
pub struct RemoteReachable<F> {
    /// Builds the request to the remote from the context, with the client its connection uses.
    /// `None` skips the check.
    pub request: F,
}

#[async_trait]
impl<S: Send, F: Fn(&S) -> Option<reqwest::RequestBuilder> + Send + Sync> InstallStep<S>
    for RemoteReachable<F>
{
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking the server answers"
    }
    async fn run(&self, ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        let Some(request) = (self.request)(&ctx.settings) else {
            return Ok(());
        };
        check_remote(request).await.map_err(|(problem, detail)| {
            StepError::warning(InstallFailure::Unreachable(problem), detail)
        })
    }
}

/// Send `request` once and classify what went wrong, if anything.
pub async fn check_remote(
    request: reqwest::RequestBuilder,
) -> Result<(), (NetworkProblem, String)> {
    let response = request
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| (NetworkProblem::from_transport(&e), error_chain(&e)))?;

    if let Some(skew) = clock_skew(&response)
        && skew > MAX_CLOCK_SKEW
    {
        return Err((
            NetworkProblem::CertificateDates,
            format!(
                "this host's clock is {} minutes away from the server's",
                skew.as_secs() / 60
            ),
        ));
    }

    let status = response.status();
    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err((
            NetworkProblem::from_status(status),
            format!("the server returned {status}"),
        ));
    }
    Ok(())
}

/// The difference between this host's clock and the response's `Date` header.
fn clock_skew(response: &reqwest::Response) -> Option<Duration> {
    let date = response
        .headers()
        .get(reqwest::header::DATE)?
        .to_str()
        .ok()?;
    let remote = chrono::DateTime::parse_from_rfc2822(date).ok()?;
    let delta = crate::server::shared::clock::now().signed_duration_since(remote);
    delta.abs().to_std().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_release_below_the_stated_floor_warns_and_the_warning_names_both() {
        let v = semver::Version::new;
        let linux = DaemonOs::Linux
            .minimum_version(ServerArch::Amd64, InstallTarget::Daemon)
            .unwrap();
        let below = v(linux.major, linux.minor.saturating_sub(1), 0);
        let detail = below_minimum(DaemonOs::Linux, InstallTarget::Daemon, &below, &linux)
            .expect("an older kernel warns");
        assert!(detail.contains(&below.to_string()), "{detail}");
        for at_or_above in [
            linux.clone(),
            v(linux.major, linux.minor, 9),
            v(linux.major + 3, 0, 0),
        ] {
            assert_eq!(
                below_minimum(DaemonOs::Linux, InstallTarget::Daemon, &at_or_above, &linux),
                None
            );
        }

        // Windows Server 2016 (build 14393) runs the daemon, but is below the server's floor.
        let server_2016 = v(10, 0, 14393);
        for (target, warns) in [
            (InstallTarget::Daemon, false),
            (InstallTarget::Server, true),
        ] {
            let floor = DaemonOs::Windows
                .minimum_version(ServerArch::Amd64, target)
                .unwrap();
            assert_eq!(
                below_minimum(DaemonOs::Windows, target, &server_2016, &floor).is_some(),
                warns,
                "{target:?}"
            );
        }
    }

    #[test]
    fn a_bound_port_is_in_use() {
        // Another test can take a port the moment it's freed, so one free port out of several proves it.
        let freed = (0..5).any(|_| {
            let listener = TcpListener::bind(("0.0.0.0", 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            assert!(port_in_use(port));
            drop(listener);
            !port_in_use(port)
        });
        assert!(freed);
    }

    #[tokio::test]
    async fn an_unresolvable_host_is_classified_as_dns() {
        let (problem, _) = check_remote(
            crate::server::shared::outbound::local_client()
                .build()
                .unwrap()
                .get("http://scanopy-preflight.invalid/"),
        )
        .await
        .unwrap_err();
        assert_eq!(problem, NetworkProblem::Dns);
    }
}
