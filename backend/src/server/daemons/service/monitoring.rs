//! Inactivity standby detection and the daemon version gauge.
use super::*;
use crate::server::metrics::DaemonVersionLabel;

impl DaemonService {
    // ========================================================================
    // Inactivity standby
    // ========================================================================

    /// Check all active daemons for inactivity (no completed discovery in 30 days) and put them on
    /// standby. The daemon's Standby Issue tells its owner and installer.
    pub async fn check_daemon_inactivity(&self) -> Result<()> {
        let cutoff = crate::server::shared::clock::now() - chrono::Duration::days(30);

        // Get all non-standby daemons created more than 30 days ago
        let active_daemons = self
            .get_all(StorableFilter::<Daemon>::new_for_active_daemons().created_before(cutoff))
            .await?;

        for mut daemon in active_daemons {
            // Skip daemons still within their post-reactivation grace window
            // so a freshly-restarted daemon has time for a scheduled
            // discovery to complete before inactivity is re-evaluated.
            if is_within_standby_grace(
                daemon.base.standby_cleared_at,
                crate::server::shared::clock::now(),
            ) {
                tracing::debug!(
                    daemon_id = %daemon.id,
                    cleared_at = ?daemon.base.standby_cleared_at,
                    "Skipping inactivity check (within standby-clear grace)"
                );
                continue;
            }

            // Check for historical discoveries completed by this daemon
            let filter = StorableFilter::<Discovery>::new_from_uuid_column("daemon_id", &daemon.id)
                .historical_discovery();
            let discoveries = self.discovery_service.get_all(filter).await?;

            // Find the most recent finished_at from Historical discoveries
            let last_finished = discoveries
                .iter()
                .filter_map(|d| d.base.run_type.historical_results()?.finished_at)
                .max();

            let should_standby = match last_finished {
                Some(finished) => finished < cutoff,
                None => true, // No historical records at all
            };

            if should_standby {
                daemon.base.standby = true;
                self.update(
                    &mut daemon,
                    AuthenticatedEntity::System,
                    UpdateReason::DaemonStandbyChanged,
                )
                .await?;
            }
        }

        Ok(())
    }
}

/// How recently a daemon must have been seen to count in `scanopy_daemons`.
const VERSION_GAUGE_WINDOW: chrono::Duration = chrono::Duration::hours(24);

impl DaemonService {
    /// Sets `scanopy_daemons{daemon_version}` from every daemon seen in the last day. `previous`
    /// holds the labels the last pass set; a label this pass no longer has is set to 0, so a
    /// version that leaves the fleet stops reading its last count.
    pub async fn record_daemon_versions(
        &self,
        previous: &mut std::collections::BTreeSet<DaemonVersionLabel>,
    ) -> Result<()> {
        let daemons = self.get_all(StorableFilter::<Daemon>::new()).await?;
        let counts = daemon_version_counts(&daemons, crate::server::shared::clock::now());
        for (label, count) in daemon_version_gauge_values(previous, &counts) {
            crate::server::metrics::gauge("scanopy_daemons", &[("daemon_version", &label)])
                .set(count as f64);
        }
        *previous = counts.into_keys().collect();
        Ok(())
    }
}

/// Daemons seen within `VERSION_GAUGE_WINDOW`, counted by the exact version each last reported:
/// `none` when it never reported one, `unknown` when it is beyond this server's release line.
/// Patch-level, since sunset ceilings are patch-level.
pub(crate) fn daemon_version_counts(
    daemons: &[Daemon],
    now: DateTime<Utc>,
) -> std::collections::BTreeMap<DaemonVersionLabel, u64> {
    let mut counts = std::collections::BTreeMap::new();
    for daemon in daemons.iter().filter(|d| {
        d.base
            .last_seen
            .is_some_and(|seen| now - seen <= VERSION_GAUGE_WINDOW)
    }) {
        let label = DaemonVersionLabel::release(daemon.base.version.as_ref());
        *counts.entry(label).or_insert(0) += 1;
    }
    counts
}

/// The values to set this pass: every current count, plus 0 for each label set last pass that
/// has none now.
fn daemon_version_gauge_values(
    previous: &std::collections::BTreeSet<DaemonVersionLabel>,
    counts: &std::collections::BTreeMap<DaemonVersionLabel, u64>,
) -> Vec<(DaemonVersionLabel, u64)> {
    previous
        .iter()
        .filter(|label| !counts.contains_key(*label))
        .map(|label| (label.clone(), 0))
        .chain(counts.iter().map(|(label, count)| (label.clone(), *count)))
        .collect()
}

#[cfg(test)]
mod version_gauge_tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn release(version: &str) -> DaemonVersionLabel {
        DaemonVersionLabel::Release(Version::parse(version).unwrap())
    }

    fn seen(version: Option<&str>, hours_ago: i64, now: DateTime<Utc>) -> Daemon {
        let mut d = crate::tests::daemon(&Uuid::new_v4(), &Uuid::new_v4());
        d.base.version = version.map(|v| Version::parse(v).unwrap());
        d.base.last_seen = Some(now - chrono::Duration::hours(hours_ago));
        d
    }

    #[test]
    fn counts_recent_daemons_by_exact_version() {
        let now = crate::server::shared::clock::now();
        let daemons = vec![
            seen(Some("0.17.4"), 1, now),
            seen(Some("0.17.4"), 2, now),
            seen(Some("0.17.5"), 1, now),
            seen(None, 1, now),
            seen(Some("999.0.0"), 1, now),
            seen(Some("0.14.19"), 25, now),
        ];
        let counts = daemon_version_counts(&daemons, now);
        assert_eq!(
            counts,
            BTreeMap::from([
                (release("0.17.4"), 2),
                (release("0.17.5"), 1),
                (DaemonVersionLabel::None, 1),
                (DaemonVersionLabel::Unknown, 1),
            ])
        );
    }

    #[test]
    fn a_version_gone_from_the_fleet_is_set_to_zero() {
        let previous = BTreeSet::from([release("0.16.2"), release("0.17.4")]);
        let counts = BTreeMap::from([(release("0.17.4"), 3)]);
        let mut values = daemon_version_gauge_values(&previous, &counts);
        values.sort();
        assert_eq!(values, vec![(release("0.16.2"), 0), (release("0.17.4"), 3)]);
    }
}
