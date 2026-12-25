//! Post-scan link resolution: LLDP/CDP, then FDB, run in the background once a completed sweep's
//! record is written, one pass per site at a time.
//!
//! It used to run inside the daemon's completion request, before the record, so its findings were
//! in the row as written and in the digest. That tied it to the request timeout: a 10 s budget per
//! protocol, and a pass cut short by it lost everything it had found. When 25 sessions on one site
//! completed together (2026-11-23), each request ran its own full pass, every pass queued behind
//! the others and behind the site's discovery writes on the `HostDedup` lock, and most hit the
//! budget.
//!
//! Now the record is written first and the daemon acknowledged, and the pass follows on its own
//! task. Sessions that complete while a pass runs on their site wait for the next one, which
//! resolves against all of their runs at once. The pass delivers to each session's record: its
//! warnings as rows, its findings as discovery FKs, then the digest and guest removal that
//! `finish_terminal` runs straight away for everything else.

use super::dispatch::{DiscoveryFinishStep, record_finish_error};
use super::*;
use crate::server::metrics::db::attribute_to_link_resolution;
use crate::server::shared::storage::lock::LockKey;
use chrono::{DateTime, Utc};
use std::time::Duration;

/// Per protocol. Nothing waits on the pass, so this only stops one that never ends; a pass on a
/// busy site queues behind every discovery write there.
const RESOLUTION_BUDGET: Duration = Duration::from_secs(300);

/// Longest a pass waits for another server instance's pass on the same site: both of its
/// protocols at their budget, and a minute over.
const CROSS_INSTANCE_WAIT: Duration = Duration::from_secs(2 * 300 + 60);

/// A completed session whose site still has to be resolved.
pub(super) struct PendingResolution {
    session: DiscoveryUpdatePayload,
    /// The historical row the session was recorded as. `None` when writing it failed: the pass
    /// still runs for the site, with nowhere to deliver this session's findings.
    run_id: Option<Uuid>,
}

/// Sessions waiting per site. A site has an entry exactly while a task is resolving it.
#[derive(Default)]
pub(super) struct LinkResolutionQueue {
    sites: std::sync::Mutex<HashMap<Uuid, Vec<PendingResolution>>>,
}

impl LinkResolutionQueue {
    /// Add `pending` to its site's queue. True when no task is resolving the site, so the caller
    /// starts one.
    fn push(&self, site_id: Uuid, pending: PendingResolution) -> bool {
        let mut sites = self.sites.lock().unwrap_or_else(|e| e.into_inner());
        match sites.get_mut(&site_id) {
            Some(queued) => {
                queued.push(pending);
                false
            }
            None => {
                sites.insert(site_id, vec![pending]);
                true
            }
        }
    }

    /// Everything queued for the site. Empty means the task resolving it is done, and its entry
    /// is removed under the same lock, so a session queued after this starts a new task.
    fn drain(&self, site_id: Uuid) -> Vec<PendingResolution> {
        let mut sites = self.sites.lock().unwrap_or_else(|e| e.into_inner());
        let batch = sites
            .get_mut(&site_id)
            .map(std::mem::take)
            .unwrap_or_default();
        if batch.is_empty() {
            sites.remove(&site_id);
        }
        batch
    }
}

/// How a pass ended, the `outcome` label on `scanopy_link_resolution_duration_seconds`.
#[derive(Debug, Clone, Copy, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
enum ResolutionOutcome {
    Completed,
    BudgetExhausted,
    Failed,
}

fn record_pass(protocol: &'static str, outcome: ResolutionOutcome, started: std::time::Instant) {
    let outcome: &'static str = outcome.into();
    // Neither a site nor a session label: the series would be unbounded, and the use of this
    // number is its distribution.
    crate::server::metrics::histogram(
        "scanopy_link_resolution_duration_seconds",
        &[("protocol", &protocol), ("outcome", &outcome)],
    )
    .record(started.elapsed().as_secs_f64());
}

/// What one pass found, delivered to every session it resolved for.
#[derive(Default)]
struct PassFindings {
    warnings: Vec<DiscoveryWarning>,
    observed: ScannedEntityIds,
}

impl DiscoveryService {
    /// Resolve `session`'s site in the background, then deliver to its record `run_id`.
    pub(super) async fn queue_link_resolution(
        &self,
        session: DiscoveryUpdatePayload,
        run_id: Option<Uuid>,
    ) {
        let site_id = session.site_id;
        if !self
            .link_resolution
            .push(site_id, PendingResolution { session, run_id })
        {
            return;
        }
        match self.self_ref.upgrade() {
            Some(this) => {
                tokio::spawn(async move { this.resolve_site_until_idle(site_id).await });
            }
            // Only while the service is being torn down.
            None => self.resolve_site_until_idle(site_id).await,
        }
    }

    /// Resolve the site for everything queued on it, until a pass ends with nothing new queued.
    async fn resolve_site_until_idle(&self, site_id: Uuid) {
        loop {
            let batch = self.link_resolution.drain(site_id);
            if batch.is_empty() {
                return;
            }
            let findings = match self.host_service.get() {
                Some(host_service) => {
                    attribute_to_link_resolution(self.resolve_site(host_service, site_id, &batch))
                        .await
                }
                None => {
                    tracing::warn!(%site_id, "HostService not initialized; skipping link resolution");
                    PassFindings::default()
                }
            };
            for pending in batch {
                self.deliver_resolution(pending, &findings).await;
            }
        }
    }

    /// One LLDP/CDP pass and one FDB pass over the site, against the union of the batch's runs.
    ///
    /// Never fails: a pass that errors or runs out of budget is reported and the sessions are
    /// delivered what there is. Their records are already written.
    async fn resolve_site(
        &self,
        host_service: &HostService,
        site_id: Uuid,
        batch: &[PendingResolution],
    ) -> PassFindings {
        // The earliest session's clock, so a minted host carries a timestamp inside every
        // batched session's digest window: each started minutes before any of them finished.
        let scan_time = batch
            .iter()
            .filter_map(|p| p.session.finished_at)
            .min()
            .unwrap_or_else(crate::server::shared::clock::now);
        // What the daemons reported, so the pass counts only neighbours these scans re-read.
        let mut run = ScannedEntityIds::default();
        for pending in batch {
            if let Some(scanned) = &pending.session.scanned {
                run.merge(scanned.clone());
            }
        }

        // Another server instance resolving the site would contend for the same rows and locks.
        // Waiting out its pass is better than running beside it, and running anyway after the
        // wait is better than not at all.
        let mut instance_guard = match self
            .discovery_storage
            .session_lock(LockKey::LinkResolution { site_id }, CROSS_INSTANCE_WAIT)
            .await
        {
            Ok(guard) => Some(guard),
            Err(e) => {
                tracing::warn!(%site_id, error = %e, "Resolving links beside another instance's pass");
                None
            }
        };

        // The passes can take ten minutes together. One that loses the lock still finishes, as it
        // runs when the lock can't be had at all. Boxed, or handing the passes to the keep-alive
        // copies their state on the stack and overflows it.
        let passes = Box::pin(self.run_link_passes(host_service, site_id, scan_time, &run));
        let mut findings = match &mut instance_guard {
            Some(guard) => guard.keep_alive_while(|_| passes).await,
            None => passes.await,
        };
        if let Some(guard) = instance_guard
            && let Err(e) = guard.release().await
        {
            tracing::warn!(%site_id, error = %e, "Could not release the link resolution lock");
        }

        // After both passes, so a host the forwarding-table pass minted is reported by the scans
        // that minted it.
        match host_service.unconfirmed_host_warnings(site_id).await {
            Ok(warnings) => findings.warnings.extend(warnings),
            Err(e) => tracing::warn!(%site_id, error = %e, "Could not list unconfirmed hosts"),
        }

        // Devices a person set on a port these scans read, where the scan contradicts them: on
        // each run that read the port, so it is an Issue while the contradiction lasts and clears
        // on the first run that no longer sees it.
        let run_interfaces: HashSet<Uuid> = run.interface_ids.iter().copied().collect();
        match host_service
            .connected_device_warnings(site_id, &run_interfaces)
            .await
        {
            Ok(warnings) => findings.warnings.extend(warnings),
            Err(e) => {
                tracing::warn!(%site_id, error = %e, "Could not check person-set connected devices")
            }
        }

        // The ranges holding the addresses the pass minted, which the scans' own touched-subnet
        // step ran too early to see.
        match host_service
            .refresh_subnets_of_addresses(&findings.observed.ip_address_ids, scan_time)
            .await
        {
            Ok(holding) => findings.observed.merge(ScannedEntityIds {
                found_subnet_ids: holding,
                ..Default::default()
            }),
            Err(e) => tracing::warn!(
                %site_id,
                error = %e,
                "Could not refresh the subnets of addresses link resolution minted"
            ),
        }

        findings
    }

    /// The LLDP/CDP pass, then the FDB pass, each within [`RESOLUTION_BUDGET`].
    async fn run_link_passes(
        &self,
        host_service: &HostService,
        site_id: Uuid,
        scan_time: DateTime<Utc>,
        run: &ScannedEntityIds,
    ) -> PassFindings {
        let mut findings = PassFindings::default();

        let started = std::time::Instant::now();
        let lldp = tokio::time::timeout(
            RESOLUTION_BUDGET,
            host_service.resolve_lldp_links(site_id, scan_time, run),
        )
        .await;
        match lldp {
            Ok(Ok(outcome)) => {
                record_pass("lldp", ResolutionOutcome::Completed, started);
                findings.observed.merge(outcome.observed);
                findings.warnings.extend(outcome.warnings);
            }
            Ok(Err(e)) => {
                record_pass("lldp", ResolutionOutcome::Failed, started);
                tracing::warn!(%site_id, error = %e, "Neighbour resolution failed");
            }
            // Reported on the record rather than only logged: a self-hosted operator never sees
            // the server log, and a scan that silently drew no links reads as a network with none.
            Err(_) => {
                record_pass("lldp", ResolutionOutcome::BudgetExhausted, started);
                findings
                    .warnings
                    .push(DiscoveryWarning::NeighbourResolutionIncomplete {
                        budget_seconds: RESOLUTION_BUDGET.as_secs() as u32,
                        neighbours: host_service
                            .neighbour_bearing_interface_count(site_id)
                            .await,
                    });
            }
        }

        // Strictly after LLDP/CDP: the FDB filter selects ports LLDP/CDP left untouched, so
        // running it first would let it act on rows LLDP was about to claim. A budget of its own,
        // so an operator seeing its warning knows which pass stalled.
        let started = std::time::Instant::now();
        let fdb = tokio::time::timeout(
            RESOLUTION_BUDGET,
            host_service.resolve_fdb_links(site_id, scan_time),
        )
        .await;
        match fdb {
            Ok(Ok(_)) => record_pass("fdb", ResolutionOutcome::Completed, started),
            Ok(Err(e)) => {
                record_pass("fdb", ResolutionOutcome::Failed, started);
                tracing::warn!(%site_id, error = %e, "FDB link resolution failed");
            }
            Err(_) => {
                record_pass("fdb", ResolutionOutcome::BudgetExhausted, started);
                findings
                    .warnings
                    .push(DiscoveryWarning::FdbResolutionIncomplete {
                        budget_seconds: RESOLUTION_BUDGET.as_secs() as u32,
                        interfaces: host_service.unresolved_fdb_interface_count(site_id).await,
                    });
            }
        }

        findings
    }

    /// Give one session what the pass found: warning rows and discovery FKs on its record, then
    /// its digest and guest removal, which waited for the pass.
    async fn deliver_resolution(&self, pending: PendingResolution, findings: &PassFindings) {
        let PendingResolution {
            mut session,
            run_id,
        } = pending;
        session.warnings.extend(findings.warnings.iter().cloned());
        session
            .scanned
            .get_or_insert_with(Default::default)
            .merge(findings.observed.clone());

        self.publish_warning_events(
            session.site_id,
            session.session_id,
            session.daemon_id,
            &findings.warnings,
        )
        .await;

        if let Some(run_id) = run_id {
            if let Err(e) = self
                .warning_service
                .record_for_run(run_id, session.site_id, &findings.warnings)
                .await
            {
                record_finish_error(DiscoveryFinishStep::WarningRecords);
                tracing::error!(
                    session_id = %session.session_id,
                    discovery_id = %run_id,
                    error = %e,
                    "Failed to record link resolution warnings for historical discovery"
                );
            }
            if let Some(host_service) = self.host_service.get()
                && let Err(e) = host_service
                    .stamp_discovery(&findings.observed, run_id)
                    .await
            {
                record_finish_error(DiscoveryFinishStep::DiscoveryFks);
                tracing::error!(
                    session_id = %session.session_id,
                    discovery_id = %run_id,
                    error = %e,
                    "Failed to stamp discovery FKs on what link resolution found"
                );
            }
        }

        self.digest_and_prune(&session, run_id).await;
    }

    /// The digest of a recorded completed sweep, then removal of the guests it no longer
    /// reported. Guest removal runs for any session; the digest needs the record.
    pub(super) async fn digest_and_prune(
        &self,
        session: &DiscoveryUpdatePayload,
        run_id: Option<Uuid>,
    ) {
        // The digest covers successful sweeps. A rescan is user-initiated and watched live in the
        // UI, so a digest about one host is noise. Its email goes out from the
        // `DiscoveryDigestOperation` subscriber.
        if let Some(run_id) = run_id
            && session.phase == DiscoveryPhase::Complete
            && session.discovery_type.rescan_target_host_ids().is_none()
            && let Some(digest_service) = self.digest_service.get()
        {
            // `scanned` is how the digest tells a child removed from a scanned host from one the
            // scan never looked at. A daemon that sent none gets an empty set.
            let empty = ScannedEntityIds::default();
            let scanned = session.scanned.as_ref().unwrap_or(&empty);
            // Not retried: it may have published the digest, and so sent its emails, before
            // failing, and a second run would send them again.
            if let Err(e) = digest_service
                .compute_and_publish(session, scanned, run_id)
                .await
            {
                record_finish_error(DiscoveryFinishStep::Digest);
                tracing::error!(
                    session_id = %session.session_id,
                    error = %e,
                    "Failed to compute the discovery digest"
                );
            }
        }

        // Guests a run no longer reported under the hosts whose guests it listed in full were
        // removed. After the digest, which reports them as removed from the stored rows.
        if let Some(scanned) = session.scanned.as_ref()
            && let Some(host_service) = self.host_service.get()
            && let Err(e) = host_service
                .remove_unreported_guests(
                    session.site_id,
                    scanned,
                    &session.credential_results,
                    AuthenticatedEntity::System,
                )
                .await
        {
            tracing::error!(
                session_id = %session.session_id,
                error = %e,
                "Failed to remove guests the run no longer reported"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(site_id: Uuid) -> PendingResolution {
        PendingResolution {
            session: DiscoveryUpdatePayload::new(
                Uuid::new_v4(),
                Uuid::new_v4(),
                site_id,
                DiscoveryType::default(),
                None,
            ),
            run_id: Some(Uuid::new_v4()),
        }
    }

    /// Sessions completing while their site is being resolved join one batch rather than starting
    /// passes of their own. Another site starts its own. Once a task drains nothing, the next
    /// session starts a task again.
    #[test]
    fn sessions_queued_during_a_pass_share_the_next_one() {
        let queue = LinkResolutionQueue::default();
        let (site, other) = (Uuid::new_v4(), Uuid::new_v4());

        assert!(
            queue.push(site, pending(site)),
            "the first session starts a task"
        );
        assert_eq!(queue.drain(site).len(), 1);

        assert!(!queue.push(site, pending(site)), "a pass is running");
        assert!(!queue.push(site, pending(site)));
        assert!(
            queue.push(other, pending(other)),
            "another site resolves on its own"
        );
        assert_eq!(queue.drain(site).len(), 2, "both share the next pass");

        assert!(queue.drain(site).is_empty(), "the task ends");
        assert!(
            queue.push(site, pending(site)),
            "and the next session starts one"
        );
    }
}
