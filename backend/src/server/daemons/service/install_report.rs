//! Install reports: the stages `scanopy daemon install` reports, and refusals of a provisioned
//! daemon's first connection. The setup wizard shows them as the install's progress.
use super::*;
use crate::installer::report::{InstallFailure, InstallOutcome, InstallReport, InstallTarget};
use crate::server::daemons::r#impl::api::DaemonInstallCheck;
use crate::server::live_updates::types::LiveDaemonUpdate;
use crate::server::shared::events::types::AnalyticsOperation;

impl DaemonService {
    /// Store the latest report from this daemon's installer. `daemon_id` and `site_id` come from
    /// the daemon's key.
    pub async fn record_install_report(
        &self,
        daemon_id: Uuid,
        site_id: Uuid,
        report: InstallReport,
        auth: AuthenticatedEntity,
    ) -> Result<(), ApiError> {
        // A shared key names its daemon by header, so the id proves nothing on its own. A daemon on
        // another site gets the same error as a missing one.
        let mut daemon = self
            .get_by_id(&daemon_id)
            .await?
            .filter(|d| d.base.site_id == site_id)
            .ok_or_else(|| ApiError::entity_not_found::<Daemon>(daemon_id))?;
        let running = report.outcome == InstallOutcome::Running;
        if daemon.base.install_report.is_some_and(|current| {
            // The server collects a ServerPoll install's report on every poll, so the same
            // report arrives again and again. It keeps the time it first arrived, except for a
            // running stage, whose time is the last sign the install is alive.
            (current.stage == report.stage && current.outcome == report.outcome && !running)
                || !current.replaced_by(&report)
        }) {
            return Ok(());
        }
        daemon.base.install_report = Some(report);
        let daemon = self
            .update(
                &mut daemon,
                auth.clone(),
                UpdateReason::DaemonInstallReported,
            )
            .await?;
        self.announce_install_report(&daemon);
        // A heartbeat is not a step of the install, so it publishes nothing.
        if !running {
            self.publish_install_reported(&daemon, &report, auth).await;
        }
        Ok(())
    }

    /// What this daemon's first connection would meet, for `scanopy daemon install` to check
    /// before it installs anything and to watch for the connection after: the refusal the server
    /// would answer with, and whether the daemon has connected. Changes nothing.
    pub async fn install_check(
        &self,
        daemon_id: Uuid,
        site_id: Uuid,
        version: &Version,
        os: Option<DaemonOs>,
    ) -> Result<DaemonInstallCheck, ApiError> {
        let daemon = self
            .get_by_id(&daemon_id)
            .await?
            .filter(|d| d.base.site_id == site_id)
            .ok_or_else(|| ApiError::entity_not_found::<Daemon>(daemon_id))?;
        let refusal = if DaemonVersionPolicy::default().rejects(version) {
            Some(InstallFailure::VersionTooOld)
        } else if daemon.base.clone().accept_reported_os(os).is_err() {
            Some(InstallFailure::OsMismatch)
        } else {
            None
        };
        Ok(DaemonInstallCheck {
            refusal,
            connected: daemon.base.last_seen.is_some(),
        })
    }

    /// Record why the server refused a daemon that has never connected, so the setup wizard shows
    /// the cause instead of waiting. A daemon that has connected before is past its install, and
    /// its health already shows a refusal. Best effort: the refusal itself is the response.
    pub(crate) async fn record_install_refusal(&self, daemon_id: Uuid, failure: InstallFailure) {
        let mut daemon = match self.get_by_id(&daemon_id).await {
            Ok(Some(daemon)) if daemon.base.last_seen.is_none() => daemon,
            Ok(_) => return,
            Err(e) => {
                tracing::warn!(%daemon_id, error = %e, "Couldn't load the daemon to record its refusal");
                return;
            }
        };
        let report = InstallReport::failed(failure);
        daemon.base.install_report = Some(report);
        match self
            .update(
                &mut daemon,
                AuthenticatedEntity::System,
                UpdateReason::DaemonInstallReported,
            )
            .await
        {
            Ok(daemon) => {
                self.announce_install_report(&daemon);
                self.publish_install_reported(&daemon, &report, AuthenticatedEntity::System)
                    .await;
            }
            Err(e) => {
                tracing::warn!(%daemon_id, error = %e, "Couldn't record the daemon's refusal");
            }
        }
    }

    /// Publish `install_reported`, bounded values only: the stage and the coded failure.
    async fn publish_install_reported(
        &self,
        daemon: &Daemon,
        report: &InstallReport,
        auth: AuthenticatedEntity,
    ) {
        let Ok(Some(site)) = self.site_service.get_by_id(&daemon.base.site_id).await else {
            return;
        };
        self.event_bus
            .publish(Event::new(
                OrgScope {
                    organization_id: site.base.organization_id,
                },
                AnalyticsOperation::InstallReported {
                    target: InstallTarget::Daemon,
                    stage: report.stage,
                    failure: report.failure(),
                },
                auth,
            ))
            .await;
    }

    pub(super) fn announce_install_report(&self, daemon: &Daemon) {
        // No subscriber is not an error: nobody has the app open.
        let _ = self.live_update_tx.send(LiveDaemonUpdate {
            id: daemon.id,
            site_id: daemon.base.site_id,
        });
    }
}
