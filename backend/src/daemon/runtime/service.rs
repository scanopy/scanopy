use crate::daemon::discovery::manager::{
    CancelTarget, DaemonDiscoverySessionManager, InitiateOutcome,
};
use crate::daemon::discovery::types::base::{DiscoveryPhase, DiscoveryTerminalReason};
use crate::daemon::runtime::state::DaemonStatus;
use crate::daemon::shared::api_client::DaemonApiClient;
use crate::daemon::shared::config::ConfigStore;
use crate::daemon::utils::base::DaemonUtils;
use crate::daemon::utils::base::{PlatformDaemonUtils, create_system_utils};
use crate::server::daemons::r#impl::api::{
    DaemonDiscoveryRequest, DaemonRegistrationRequest, DaemonRegistrationResponse,
    DaemonStartupRequest, DaemonWorkResponse, DiscoveryUpdatePayload, LegacyCapabilities,
    ServerCapabilities,
};
use crate::server::daemons::r#impl::base::{Daemon, DaemonOs};
use crate::server::shared::types::api::{ApiError, ApiErrorResponse};
use crate::server::shared::types::error_codes::ErrorCode;
use anyhow::Result;
use backon::{ExponentialBuilder, Retryable};

/// Outcome of daemon startup initialization
pub enum StartupOutcome {
    /// Successfully connected and announced/registered
    Ok,
    /// Connection failed (timeout, refused, DNS) — retryable
    ConnectionFailed(anyhow::Error),
    /// Auth failed (invalid API key) — fatal, don't poll
    AuthFailed(anyhow::Error),
    /// The server rejected this daemon's version as too old — fatal and not
    /// retryable. Distinct from AuthFailed so the process can exit non-zero with
    /// the prescriptive upgrade message instead of parking.
    VersionRejected(anyhow::Error),
    /// The server refused this daemon because it runs on a different OS from the one it was
    /// created for. Fatal and not retryable: the daemon has to be recreated for this OS, or
    /// installed on the OS it was created for.
    OsRejected(anyhow::Error),
}
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

/// Number of heartbeats between health summary logs (at 30s interval = ~5 minutes)
const HEALTH_LOG_INTERVAL: u64 = 10;

/// How often a daemon on standby asks for work. The server fails a session no daemon has picked up
/// after 5 minutes, so this leaves room for a request that is lost.
const STANDBY_POLL_INTERVAL: Duration = Duration::from_secs(2 * 60);

/// Log target for consistent daemon logging output
pub const LOG_TARGET: &str = "daemon";

/// Format a duration as human-readable uptime (e.g., "1h 23m", "45m", "2d 5h")
fn format_uptime(duration: Duration) -> String {
    let secs = duration.as_secs();
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;

    if days > 0 {
        format!("{}d {}h", days, hours)
    } else if hours > 0 {
        format!("{}h {}m", hours, mins)
    } else {
        format!("{}m", mins.max(1)) // Show at least 1m
    }
}

pub struct DaemonRuntimeService {
    pub config: Arc<ConfigStore>,
    /// `None` on a ServerPoll daemon, which the server collects from.
    pub api_client: Option<Arc<DaemonApiClient>>,
    pub utils: PlatformDaemonUtils,
    pub discovery_manager: Arc<DaemonDiscoverySessionManager>,
}

impl DaemonRuntimeService {
    pub fn new(
        config_store: Arc<ConfigStore>,
        api_client: Option<Arc<DaemonApiClient>>,
        discovery_manager: Arc<DaemonDiscoverySessionManager>,
    ) -> Self {
        Self {
            config: config_store,
            api_client,
            utils: create_system_utils(),
            discovery_manager,
        }
    }

    /// The client for a call only a DaemonPoll daemon makes.
    fn server_client(&self) -> Result<&DaemonApiClient> {
        self.api_client.as_deref().ok_or_else(|| {
            anyhow::anyhow!("A ServerPoll daemon has no server URL; the server polls it instead")
        })
    }

    /// Check if an error indicates the API key is no longer valid (rotated/revoked).
    /// Returns Some(error) if authorization failed and the daemon should stop, None otherwise.
    fn check_authorization_error(error: &anyhow::Error, daemon_id: &Uuid) -> Option<anyhow::Error> {
        if let Some(api_err) = error.downcast_ref::<ApiErrorResponse>()
            && (api_err.matches_error(&ApiError::daemon_api_key_expired())
                || api_err.matches_error(&ApiError::daemon_api_key_disabled()))
        {
            tracing::error!(
                daemon_id = %daemon_id,
                "API key is no longer valid. The key may have been rotated or revoked. \
                 Please reconfigure the daemon with a valid API key."
            );
            return Some(anyhow::anyhow!(
                "Daemon authorization failed: API key is no longer valid"
            ));
        }
        None
    }

    /// Check if an error indicates the daemon record doesn't exist on the server.
    /// This can happen if the server's database was reset or the daemon was deleted.
    fn is_daemon_not_found_error(error: &anyhow::Error, daemon_id: &Uuid) -> bool {
        error
            .downcast_ref::<ApiErrorResponse>()
            .is_some_and(|e| e.matches_error(&ApiError::entity_not_found::<Daemon>(daemon_id)))
    }

    /// Check if an error indicates an authorization failure where the daemon is registered
    /// but the API key is invalid/revoked. Should fail immediately with a clear message.
    fn is_registered_daemon_auth_error(error: &anyhow::Error) -> bool {
        error
            .downcast_ref::<ApiErrorResponse>()
            .is_some_and(|e| e.matches_error(&ApiError::not_authenticated()))
    }

    /// Check if the server rejected the daemon's saved id as belonging to a different daemon than
    /// its api key. The key is valid; the cached identity is stale (left by replacing a daemon).
    fn is_identity_mismatch_error(error: &anyhow::Error) -> bool {
        error
            .downcast_ref::<ApiErrorResponse>()
            .is_some_and(|e| e.matches_error(&ApiError::daemon_identity_mismatch()))
    }

    /// Check if an error indicates an authorization failure for an unregistered daemon.
    /// This happens during onboarding when the API key isn't active yet in the database.
    fn is_unregistered_auth_error(error: &anyhow::Error) -> bool {
        error
            .downcast_ref::<ApiErrorResponse>()
            .is_some_and(|e| e.matches_error(&ApiError::daemon_key_not_yet_active()))
    }

    /// Check if the error is the server rejecting this daemon's version as too
    /// old. Terminal and server-reachable — retrying it as an outage is wrong;
    /// the daemon must be upgraded. (`matches_error` compares the error code
    /// only, so the placeholder version args are irrelevant.)
    fn is_version_too_old_error(error: &anyhow::Error) -> bool {
        error
            .downcast_ref::<ApiErrorResponse>()
            .is_some_and(|e| e.matches_error(&ApiError::daemon_version_too_old("", "")))
    }

    /// Check if the error is the server refusing this daemon for running on a different OS from
    /// the one it was created for. Terminal, like a version rejection.
    fn is_os_mismatch_error(error: &anyhow::Error) -> bool {
        error
            .downcast_ref::<ApiErrorResponse>()
            .is_some_and(|e| e.matches_error(&ApiError::daemon_os_mismatch("", "")))
    }

    /// Maximum consecutive poll failures before falling back to outer retry loop
    const MAX_POLL_RETRIES: usize = 5;

    /// Tell the server a session it dispatched was refused because another is running, so it
    /// ends the session now instead of waiting for the stall sweep. Sent directly: the usual
    /// update path reports on the running session, and this one never started.
    async fn report_refused_session(
        &self,
        request: &DaemonDiscoveryRequest,
        running: Uuid,
        age: Duration,
    ) {
        let Some(api_client) = &self.api_client else {
            return;
        };
        let (daemon_id, site_id) =
            match (self.config.get_id().await, self.config.get_site_id().await) {
                (Ok(daemon_id), Ok(Some(site_id))) => (daemon_id, site_id),
                _ => return,
            };

        let mut payload = DiscoveryUpdatePayload::new(
            request.session_id,
            daemon_id,
            site_id,
            request.discovery_type.clone(),
            // The server replaces its stored session with this payload, so the historical row
            // keeps its discovery only if the payload names it.
            Some(request.discovery_id),
        );
        payload.phase = DiscoveryPhase::Failed;
        payload.error = Some(format!(
            "The daemon was already running session {running} (for {}s) and refused this one",
            age.as_secs()
        ));
        payload.finished_at = Some(crate::server::shared::clock::now());
        payload.reason = Some(DiscoveryTerminalReason::DaemonBusy);

        let path = format!("/api/v1/discoveries/{}/update", request.session_id);
        if let Err(e) = api_client
            .post_no_data(
                &path,
                &payload,
                "Failed to report refused discovery session",
            )
            .await
        {
            tracing::warn!(
                target: LOG_TARGET,
                session_id = %request.session_id,
                error = %e,
                "Could not tell the server a discovery session was refused"
            );
        }
    }

    pub async fn request_work(&self) -> Result<()> {
        let api_client = self.server_client()?;
        let interval_secs = self.config.get_heartbeat_interval().await?;
        let interval = Duration::from_secs(interval_secs);

        let mut interval_timer = tokio::time::interval(interval);
        interval_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut poll_count: u64 = 0;
        let mut on_standby = false;
        let start_time = std::time::Instant::now();

        loop {
            interval_timer.tick().await;

            if self.config.get_site_id().await?.is_none() {
                tracing::warn!(target: LOG_TARGET, "Work request skipped - site_id not configured");
                continue;
            }

            // Re-read identity every tick rather than caching it before the loop. This poll
            // starts as soon as the daemon does — which, for a daemon that is configured later
            // over /api/initialize, is before it has any identity at all. The register /
            // first-contact handshake is what assigns the id (and may rewrite the name), so a
            // value captured up front is the placeholder, not the daemon.
            let daemon_id = self.config.get_id().await?;
            let name = self.config.get_name().await?;
            let mode = self.config.get_mode().await?;

            // Nil means the handshake has not happened yet. Polling with it would 404 and be
            // read as "record deleted", tipping a daemon that is merely still starting up into
            // standby. Wait for the identity instead.
            if daemon_id.is_nil() {
                tracing::debug!(target: LOG_TARGET, "Work request skipped - awaiting server-assigned daemon id");
                continue;
            }

            poll_count += 1;
            tracing::debug!(target: LOG_TARGET, daemon_id = %daemon_id, "Polling server for work");

            let path = format!("/api/daemons/{}/request-work", daemon_id);
            let (interfaced_subnets, interfaces_fingerprint) = self
                .discovery_manager
                .discovery_service()
                .status_interfaces()
                .await;

            let status_payload = DaemonStatus {
                // URL not sent - server manages this via provisioning
                url: None,
                name: name.clone(),
                mode,
                version: Some(semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap()),
                capabilities: LegacyCapabilities::default(),
                interfaced_subnets,
                interfaces_fingerprint,
                ready_for_work: !self.discovery_manager.is_discovery_running().await,
                os: Some(DaemonOs::current()),
            };

            // Use backon for retry with exponential backoff
            let result = (|| async {
                api_client
                    .post::<_, DaemonWorkResponse<DaemonDiscoveryRequest>>(
                        &path,
                        &status_payload,
                        "Failed to request work",
                    )
                    .await
            })
            .retry(
                ExponentialBuilder::default()
                    .with_min_delay(Duration::from_secs(1))
                    .with_max_delay(Duration::from_secs(30))
                    .with_max_times(Self::MAX_POLL_RETRIES),
            )
            .when(|e| {
                // Don't retry auth errors - exit immediately
                Self::check_authorization_error(e, &daemon_id).is_none()
                    // Don't retry API errors (structured responses from server)
                    && e.downcast_ref::<ApiErrorResponse>().is_none()
            })
            .notify(|e, dur| {
                tracing::warn!(
                    target: LOG_TARGET,
                    "Server unreachable, retrying in {:.0?}... ({})",
                    dur,
                    e
                );
            })
            .await;

            match result {
                Ok(work) => {
                    if on_standby {
                        on_standby = false;
                        tracing::info!(target: LOG_TARGET, "Standby ended");
                    }
                    let request = work.next_session;
                    if work.cancel {
                        let target = CancelTarget::from_work_response(
                            self.discovery_manager.running_session_id().await,
                            work.cancel,
                            work.cancel_session_id,
                        );
                        let cancelled = match target {
                            Some(target) => self.discovery_manager.cancel(target).await,
                            None => false,
                        };
                        tracing::info!(
                            target: LOG_TARGET,
                            cancelled,
                            cancel_session_id = ?work.cancel_session_id,
                            "Received cancellation request from server"
                        );
                    }

                    if let Some(request) = request {
                        tracing::info!(
                            target: LOG_TARGET,
                            "Discovery session received: {} ({:?})",
                            request.session_id,
                            request.discovery_type
                        );
                        if let InitiateOutcome::Busy { running, age } = self
                            .discovery_manager
                            .try_initiate_session(request.clone())
                            .await
                        {
                            self.report_refused_session(&request, running, age).await;
                        }
                    }
                }
                Err(e) => {
                    // Check if daemon record was deleted or DB was reset
                    if let Some(api_err) = e.downcast_ref::<ApiErrorResponse>()
                        && api_err.matches_error(&ApiError::coded(
                            axum::http::StatusCode::NOT_FOUND,
                            ErrorCode::DaemonNotRegistered,
                        ))
                    {
                        tracing::error!(
                            target: LOG_TARGET,
                            daemon_id = %daemon_id,
                            "Daemon not found on server — deleted or database was reset. \
                             Entering standby. Reinstall or reconfigure the daemon to resume. \
                             Waiting for shutdown signal (Ctrl+C)..."
                        );
                        tokio::signal::ctrl_c().await.ok();
                        return Err(anyhow::anyhow!("Daemon not registered — shutting down"));
                    }

                    // Check if daemon has been put on standby (inactivity)
                    if let Some(api_err) = e.downcast_ref::<ApiErrorResponse>()
                        && api_err.matches_error(&ApiError::coded(
                            axum::http::StatusCode::FORBIDDEN,
                            ErrorCode::DaemonStandby,
                        ))
                    {
                        let next_request = interval.max(STANDBY_POLL_INTERVAL);
                        if !on_standby {
                            on_standby = true;
                            tracing::warn!(
                                target: LOG_TARGET,
                                "Daemon is on standby: it has completed no scan in 30 days. Start a \
                                 scan in the app to end standby. The daemon checks for one every {}s.",
                                next_request.as_secs()
                            );
                        }
                        interval_timer.reset_after(next_request);
                        continue;
                    }

                    if let Some(auth_error) = Self::check_authorization_error(&e, &daemon_id) {
                        return Err(auth_error);
                    }
                    // Backon exhausted retries - exit the daemon
                    let server_url = self.config.get_server_url().await.unwrap_or_default();
                    tracing::error!(
                        target: LOG_TARGET,
                        "Lost connection to server at {} after {} retries: {}. Check that the server is running and reachable.",
                        server_url,
                        Self::MAX_POLL_RETRIES,
                        e
                    );
                    return Err(anyhow::anyhow!(
                        "Lost connection to server at {}",
                        server_url
                    ));
                }
            }

            // Periodic health summary
            if poll_count.is_multiple_of(HEALTH_LOG_INTERVAL) {
                let uptime = start_time.elapsed();
                let uptime_str = format_uptime(uptime);
                let discovery_active = self.discovery_manager.is_discovery_running().await;

                tracing::info!(
                    target: LOG_TARGET,
                    "Health: OK | Uptime: {} | Polls: {} | Discovery: {}",
                    uptime_str,
                    poll_count,
                    if discovery_active { "active" } else { "idle" }
                );
            }
        }
    }

    pub async fn initialize_services(
        &self,
        site_id: Uuid,
        api_key: String,
    ) -> Result<StartupOutcome> {
        self.config.set_site_id(site_id).await?;
        self.config.set_api_key(api_key).await?;

        // ServerPoll daemons don't announce or self-register: they're provisioned via the server
        // UI and wait for the server to poll them.
        if self.api_client.is_none() {
            tracing::info!(
                target: LOG_TARGET,
                "  Status:          ServerPoll mode - skipping registration (daemon must be provisioned via server)"
            );
            return Ok(StartupOutcome::Ok);
        }

        // The last run crashed: tell the server, so a daemon that never gets as far as connecting
        // shows why in its setup wizard. Best effort, and only the fact that it crashed.
        //
        // Install reports paused until the Terms of Service update that allows install reports. The
        // marker is still taken, so it doesn't build up across restarts. To bring the report back,
        // call `self.report_crash().await` when it was set.
        let _ = crate::daemon::runtime::crash_log::take_crash_marker();

        let mut daemon_id = self.config.get_id().await?;

        match self.announce_startup(daemon_id).await {
            Ok(_) => {
                tracing::info!(target: LOG_TARGET, "  Status:          Connected");
                // A successful startup announcement means this daemon is already registered (i.e.
                // a restart, not first launch). Init-command credentials (`--credential-id`) are
                // applied only at first registration, so warn if they were passed again.
                if self
                    .config
                    .get_integration_targets()
                    .await
                    .map(|t| !t.is_empty())
                    .unwrap_or(false)
                {
                    tracing::warn!(
                        target: LOG_TARGET,
                        "Init-command credentials (--credential-id) are applied only at first \
                         registration; this daemon is already registered. Manage its credentials \
                         in the Scanopy UI instead."
                    );
                }
                return Ok(StartupOutcome::Ok);
            }
            Err(e) if Self::is_daemon_not_found_error(&e, &daemon_id) => {
                tracing::info!(target: LOG_TARGET, "  Status:          Daemon not yet registered; beginning registration");
            }
            Err(e) if Self::is_identity_mismatch_error(&e) => {
                tracing::warn!(
                    target: LOG_TARGET,
                    saved_daemon_id = %daemon_id,
                    "  Status:          Saved daemon ID belongs to a different daemon than this API key; registering as the key's daemon"
                );
                self.config.forget_server_identity().await?;
                daemon_id = self.config.get_id().await?;
            }
            Err(e) if Self::is_version_too_old_error(&e) => {
                return Ok(StartupOutcome::VersionRejected(e));
            }
            Err(e) if Self::is_os_mismatch_error(&e) => {
                return Ok(StartupOutcome::OsRejected(e));
            }
            Err(e)
                if Self::is_registered_daemon_auth_error(&e)
                    || Self::is_unregistered_auth_error(&e) =>
            {
                return Ok(StartupOutcome::AuthFailed(e));
            }
            Err(e) => {
                return Ok(StartupOutcome::ConnectionFailed(e));
            }
        }

        match self.register_with_server(daemon_id, site_id).await {
            Ok(()) => Ok(StartupOutcome::Ok),
            // Version rejection is terminal and gets its own outcome so the process
            // exits non-zero with the upgrade message rather than a generic reject.
            Err(e) if Self::is_version_too_old_error(&e) => Ok(StartupOutcome::VersionRejected(e)),
            Err(e) if Self::is_os_mismatch_error(&e) => Ok(StartupOutcome::OsRejected(e)),
            // A definitive server response (any ApiErrorResponse — "must be provisioned",
            // key not active, demo mode) is terminal: the server is reachable
            // and answered, so retrying it as "unreachable" is wrong. Only transport failures
            // (which are NOT an ApiErrorResponse) fall through to the retryable ConnectionFailed.
            Err(e) if e.downcast_ref::<ApiErrorResponse>().is_some() => {
                Ok(StartupOutcome::AuthFailed(e))
            }
            Err(e) => Ok(StartupOutcome::ConnectionFailed(e)),
        }
    }

    // Helper function to get daemon url if override is being used, or fallback to default ip + port if not
    pub async fn get_daemon_url(&self) -> Result<String> {
        if let Some(daemon_url) = self.config.get_daemon_url().await? {
            Ok(daemon_url)
        } else {
            let bind_address = self.config.get_bind_address().await?;
            let daemon_ip = if bind_address == "0.0.0.0" || bind_address == "::" {
                self.utils.get_own_ip_address()?
            } else {
                bind_address.parse::<IpAddr>()?
            };
            let daemon_port = self.config.get_port().await?;
            Ok(format!("http://{}:{}", daemon_ip, daemon_port))
        }
    }

    /// Maximum number of registration retries (about 5 minutes with backoff)
    pub async fn register_with_server(&self, daemon_id: Uuid, site_id: Uuid) -> Result<()> {
        let api_client = self.server_client()?;
        let config = &self.config;
        let mode = config.get_mode().await?;
        let name = config.get_name().await?;
        let version = env!("CARGO_PKG_VERSION");

        let user_id = config.get_user_id().await?.unwrap_or(Uuid::nil());

        let integration_targets = config.get_integration_targets().await?;

        let registration_request = DaemonRegistrationRequest {
            daemon_id,
            site_id,
            // URL not sent - server manages this via provisioning for ServerPoll,
            // and doesn't need it for DaemonPoll
            url: None,
            name: name.clone(),
            mode,
            capabilities: LegacyCapabilities {
                interfaced_subnet_ids: Vec::new(),
            },
            user_id,
            version: Some(version.to_string()),
            integration_targets,
            os: Some(DaemonOs::current()),
        };

        tracing::info!(target: LOG_TARGET, "Registering with server:");
        tracing::info!(target: LOG_TARGET, "  Daemon ID:       {}", daemon_id);
        tracing::info!(target: LOG_TARGET, "  Site ID:         {}", site_id);
        tracing::info!(target: LOG_TARGET, "  Version:         {}", version);

        let result = api_client
            .post::<_, DaemonRegistrationResponse>(
                "/api/daemons/register",
                &registration_request,
                "Registration failed",
            )
            .await;

        match result {
            Ok(response) => {
                tracing::info!(target: LOG_TARGET, "Registration successful");
                if let Some(caps) = response.server_capabilities {
                    tracing::info!(target: LOG_TARGET, "  Server version:  {}", caps.server_version);
                    if let Some(v) = &caps.last_unsupported_daemon_version {
                        tracing::info!(target: LOG_TARGET, "  Rejects daemons up to: {}", v);
                    }
                    // Surface any deprecation/sunset warnings on the register path
                    // too — previously only the startup-announce path logged them,
                    // so a first-time-registering deprecated daemon saw nothing.
                    caps.log_warnings();
                }
                // Cache the server-authoritative identity. For a provisioned daemon the
                // server resolves the record from the 1:1 key (ignoring the id/site we
                // sent), so persist what it returns for subsequent starts.
                if response.daemon.id != daemon_id
                    && let Err(e) = self.config.set_id(response.daemon.id).await
                {
                    tracing::warn!(target: LOG_TARGET, error = %e, "Failed to cache server-assigned daemon ID");
                }
                if response.daemon.base.site_id != site_id
                    && let Err(e) = self.config.set_site_id(response.daemon.base.site_id).await
                {
                    tracing::warn!(target: LOG_TARGET, error = %e, "Failed to cache server-assigned site ID");
                }
                if response.daemon.base.name != name
                    && let Err(e) = self
                        .config
                        .set_name(response.daemon.base.name.clone())
                        .await
                {
                    tracing::warn!(target: LOG_TARGET, error = %e, "Failed to cache server-assigned daemon name");
                }
                Ok(())
            }
            Err(e) => Self::handle_registration_error(&e, daemon_id, &self.config).await,
        }
    }

    /// Handle registration errors with user-friendly messages
    async fn handle_registration_error(
        e: &anyhow::Error,
        daemon_id: Uuid,
        config: &Arc<ConfigStore>,
    ) -> Result<()> {
        // Check for API error responses first. Any of these means the server is REACHABLE and
        // answered definitively — log a case-specific message, then return the typed error
        // PRESERVED (not flattened to a string) so the caller can classify it as a terminal
        // registration failure instead of retrying it as if the server were unreachable.
        if let Some(api_err) = e.downcast_ref::<ApiErrorResponse>() {
            if api_err.matches_error(&ApiError::daemon_version_too_old("", "")) {
                tracing::error!(
                    target: LOG_TARGET,
                    daemon_id = %daemon_id,
                    "Daemon version is older than the server version. \
                     Please update the daemon binary to match the server. \
                     Download the latest version from the Scanopy UI under Discover > Daemons."
                );
            } else if api_err.matches_error(&ApiError::daemon_not_provisioned()) {
                tracing::error!(
                    target: LOG_TARGET,
                    daemon_id = %daemon_id,
                    "This daemon is not provisioned. Provision it in the Scanopy UI and re-run the install command."
                );
            } else if api_err.matches_error(&ApiError::daemon_key_not_yet_active()) {
                let server_url = config.get_server_url().await.unwrap_or_default();
                tracing::error!(
                    target: LOG_TARGET,
                    daemon_id = %daemon_id,
                    "API key rejected by server at {}. Re-run the install command from the Scanopy UI to generate a new key.",
                    server_url
                );
            } else if api_err.matches_error(&ApiError::demo_mode_blocked()) {
                tracing::error!(
                    target: LOG_TARGET,
                    daemon_id = %daemon_id,
                    "This Scanopy instance is running in demo mode. Daemon registration is disabled."
                );
            } else {
                tracing::error!(
                    target: LOG_TARGET,
                    daemon_id = %daemon_id,
                    "Registration rejected by server: {}",
                    api_err
                );
            }
            return Err(anyhow::Error::new(api_err.clone()));
        }

        // Connection errors still need string matching (not API responses)
        let err_str = e.to_string().to_lowercase();
        let server_url = config.get_server_url().await.unwrap_or_default();

        if err_str.contains("connection refused") {
            tracing::error!(
                target: LOG_TARGET,
                daemon_id = %daemon_id,
                server_url = %server_url,
                "Connection refused by server at {}",
                server_url
            );
            return Err(anyhow::anyhow!(
                "Connection refused by server at {}. Verify the server is running.",
                server_url
            ));
        }

        if err_str.contains("timeout") || err_str.contains("timed out") {
            tracing::error!(
                target: LOG_TARGET,
                daemon_id = %daemon_id,
                server_url = %server_url,
                "Connection timed out reaching server at {}",
                server_url
            );
            return Err(anyhow::anyhow!(
                "Connection timed out reaching server at {}",
                server_url
            ));
        }

        Err(anyhow::anyhow!("Registration failed: {}", e))
    }

    /// Report that the last run crashed, as an install report on this daemon.
    // Install reports paused: unused until startup calls it again.
    #[allow(dead_code)]
    async fn report_crash(&self) {
        use crate::installer::report::{InstallFailure, InstallReportRequest};
        let Ok(client) = self.server_client() else {
            return;
        };
        let report = InstallReportRequest::failed(InstallFailure::Crashed);
        if let Err(e) = client
            .post_no_data(
                crate::installer::daemon::install::INSTALL_REPORT_PATH,
                &report,
                "Crash report failed",
            )
            .await
        {
            tracing::debug!(target: LOG_TARGET, error = %e, "Couldn't report the last crash to the server");
        }
    }

    /// Announce daemon startup to the server.
    ///
    /// Called on every daemon boot (not just first registration) to:
    /// - Report daemon version to server
    /// - Receive server capabilities and deprecation warnings
    /// - Update last_seen timestamp
    pub async fn announce_startup(&self, daemon_id: Uuid) -> Result<()> {
        let path = format!("/api/daemons/{}/startup", daemon_id);

        let request = DaemonStartupRequest {
            daemon_version: semver::Version::parse(env!("CARGO_PKG_VERSION"))?,
            os: Some(DaemonOs::current()),
        };

        let result: Result<ServerCapabilities, _> = self
            .server_client()?
            .post(&path, &request, "Startup announcement failed")
            .await;

        match result {
            Ok(capabilities) => {
                tracing::info!(target: LOG_TARGET, "  Server version:  {}", capabilities.server_version);
                if let Some(v) = &capabilities.last_unsupported_daemon_version {
                    tracing::info!(target: LOG_TARGET, "  Rejects daemons up to: {}", v);
                }

                // Log any deprecation warnings from the server
                capabilities.log_warnings();

                Ok(())
            }
            Err(e) => {
                tracing::debug!(
                    target: LOG_TARGET,
                    daemon_id = %daemon_id,
                    error = %e,
                    "Startup announcement failed"
                );
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::shared::config::AppConfig;
    use crate::daemon::shared::services::DaemonServiceFactory;
    use crate::server::daemons::r#impl::base::DaemonMode;
    use crate::server::discovery::r#impl::types::DiscoveryType;
    use crate::server::shared::types::api::ApiResponse;
    use axum::http::{StatusCode, Uri};
    use axum::response::IntoResponse;
    use std::sync::Mutex;

    /// A server that holds the daemon on standby until `session` is set, then hands it out once.
    #[derive(Clone, Default)]
    struct StandbyServer {
        requests: Arc<Mutex<Vec<String>>>,
        session: Arc<Mutex<Option<DaemonDiscoveryRequest>>>,
    }

    impl StandbyServer {
        async fn serve(&self) -> String {
            let server = self.clone();
            let app = axum::Router::new().fallback(move |uri: Uri| {
                let server = server.clone();
                async move {
                    server.requests.lock().unwrap().push(uri.path().to_string());
                    if !uri.path().ends_with("/request-work") {
                        return axum::Json(ApiResponse::success(())).into_response();
                    }
                    match server.session.lock().unwrap().take() {
                        Some(session) => axum::Json(ApiResponse::success(DaemonWorkResponse {
                            next_session: Some(session),
                            cancel: false,
                            cancel_session_id: None,
                            sends_cancel_session_id: false,
                        }))
                        .into_response(),
                        None => ApiError::coded(StatusCode::FORBIDDEN, ErrorCode::DaemonStandby)
                            .into_response(),
                    }
                }
            });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            url
        }

        fn count(&self, path_end: &str) -> usize {
            let requests = self.requests.lock().unwrap();
            requests.iter().filter(|p| p.ends_with(path_end)).count()
        }

        async fn wait_for(&self, path_end: &str, count: usize) {
            tokio::time::timeout(Duration::from_secs(10), async {
                while self.count(path_end) < count {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("no request {count} for {path_end}"));
            // The daemon reads the response and sets its next request.
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    /// Moves the clock without letting it run on by itself, which would time out live requests.
    async fn advance(by: Duration) {
        tokio::time::pause();
        tokio::time::advance(by).await;
        tokio::time::resume();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    /// A daemon on standby keeps asking, slowly, and says so once. The session a later answer
    /// carries runs without a restart.
    #[tokio::test]
    async fn a_daemon_on_standby_asks_again_and_runs_the_session_it_is_given() {
        let server = StandbyServer::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app_config = AppConfig::default();
        app_config.mode = DaemonMode::DaemonPoll;
        app_config.server_url = Some(server.serve().await);
        app_config.id = Uuid::new_v4();
        app_config.site_id = Some(Uuid::new_v4());
        app_config.daemon_api_key = Some("key".to_string());
        app_config.interfaces = vec!["scanopy-none0".to_string()];
        let config = Arc::new(ConfigStore::new(dir.path().join("config.json"), app_config));
        let services = DaemonServiceFactory::new(config, tokio::runtime::Handle::current())
            .await
            .unwrap();
        let session_id = Uuid::new_v4();

        let checks = async {
            server.wait_for("/request-work", 1).await;
            advance(STANDBY_POLL_INTERVAL - Duration::from_secs(5)).await;
            assert_eq!(
                server.count("/request-work"),
                1,
                "asked before the interval"
            );
            advance(Duration::from_secs(5)).await;
            server.wait_for("/request-work", 2).await;

            *server.session.lock().unwrap() = Some(DaemonDiscoveryRequest {
                session_id,
                discovery_type: DiscoveryType::InterfaceRefresh {
                    host_id: Uuid::new_v4(),
                },
                credential_mappings: Vec::new(),
                discovery_id: Uuid::nil(),
                subnets: Vec::new(),
            });
            advance(STANDBY_POLL_INTERVAL).await;
            server.wait_for(&format!("/{session_id}/update"), 1).await;
        };
        let ((), log) = crate::tests::paid_subscription::logged(tracing::Level::INFO, async {
            tokio::select! {
                result = services.runtime_service.request_work() => panic!("stopped asking: {result:?}"),
                () = checks => {}
            }
        })
        .await;
        assert_eq!(log.matches("Daemon is on standby").count(), 1, "{log}");
        assert_eq!(log.matches("Standby ended").count(), 1, "{log}");
    }
}
