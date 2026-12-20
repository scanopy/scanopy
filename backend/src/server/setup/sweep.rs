//! The hourly Setup sweep, over every org: reports each step when it opens and when it leaves
//! Open, with how long it stayed open and the state it went to, and on a trialing org, a first
//! step left open 24 hours, so someone can reach out while the trial runs. It also records the
//! steps the org has done.

use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};

use super::service::SetupService;
use super::types::{
    OpenSetupItem, SetupItemDiscriminants, SetupItemState, SetupOperation, SetupResolution,
};
use crate::server::{
    auth::middleware::auth::AuthenticatedEntity,
    billing::types::base::{BillingPlan, PlanStatus},
    organizations::r#impl::base::{OrgNotifications, Organization},
    shared::{
        events::{
            traits::{Event, OrgScope},
            types::UpdateReason,
        },
        services::traits::{CrudService, EventBusService},
        storage::filter::StorableFilter,
    },
};

/// How long a step stays open before the sweep reports it.
const STUCK_AFTER: Duration = Duration::hours(24);

impl SetupService {
    /// Sweep every org's Setup list at `now`. Returns the events published. One org's failure is
    /// logged and the sweep moves on.
    pub async fn sweep_all(&self, now: DateTime<Utc>) -> Result<usize> {
        let organizations = self
            .organization_service
            .get_all(StorableFilter::<Organization>::new())
            .await?;
        let mut published = 0;
        for org in organizations {
            let organization_id = org.id;
            match self.sweep_org(org, now).await {
                Ok(count) => published += count,
                Err(e) => tracing::warn!(
                    organization_id = %organization_id,
                    error = %e,
                    "Setup sweep failed for an organization"
                ),
            }
        }
        Ok(published)
    }

    async fn sweep_org(&self, org: Organization, now: DateTime<Utc>) -> Result<usize> {
        let mut ctx = self.gather(&org, None).await?;
        self.record_newly_done(&mut ctx, org.id, &AuthenticatedEntity::System)
            .await?;
        let listed: BTreeMap<SetupItemDiscriminants, SetupItemState> = Self::list(&ctx)
            .into_iter()
            .map(|entry| (SetupItemDiscriminants::from(&entry.item), entry.state))
            .collect();

        let Some(mut locked) = self.organization_service.lock_for_update(org.id).await? else {
            return Ok(0);
        };
        let before = locked.org.base.notifications.clone();
        let base = &locked.org.base;
        let trial = match (base.plan_status, base.trial_end_date) {
            (Some(PlanStatus::Trialing), Some(trial_end)) => Some(Trial {
                plan: base.plan,
                trial_end,
            }),
            _ => None,
        };
        let operations = sweep(
            &mut locked.org.base.notifications,
            &listed,
            now,
            trial.as_ref(),
        );
        if locked.org.base.notifications == before {
            locked.release().await?;
        } else {
            locked
                .save(
                    AuthenticatedEntity::System,
                    UpdateReason::OrganizationNotificationRecorded,
                )
                .await?;
        }

        let count = operations.len();
        for operation in operations {
            self.organization_service
                .event_bus()
                .publish(Event::new(
                    OrgScope {
                        organization_id: org.id,
                    },
                    operation,
                    AuthenticatedEntity::System,
                ))
                .await;
        }
        Ok(count)
    }
}

/// The trial a trialing org is on, which Stuck reports carry.
pub(crate) struct Trial {
    pub plan: BillingPlan,
    pub trial_end: DateTime<Utc>,
}

/// Advance `notifications` to the steps `listed` now, each with its state, and return what to
/// report: Resolved for each open step no longer Open, with the state it is in now, Opened for
/// each Open step not yet open, and on a `trial`, Stuck for each first step
/// ([`SetupItemDiscriminants::alerts_when_stuck`]) open `STUCK_AFTER` and never reported.
pub(crate) fn sweep(
    notifications: &mut OrgNotifications,
    listed: &BTreeMap<SetupItemDiscriminants, SetupItemState>,
    now: DateTime<Utc>,
    trial: Option<&Trial>,
) -> Vec<SetupOperation> {
    let hours_open = |open_since: DateTime<Utc>| (now - open_since).num_hours().max(0) as u32;
    let is_open =
        |item_type: &SetupItemDiscriminants| listed.get(item_type) == Some(&SetupItemState::Open);
    let mut operations = Vec::new();

    let (still_open, cleared): (Vec<OpenSetupItem>, Vec<OpenSetupItem>) =
        std::mem::take(&mut *notifications.setup_items_open)
            .into_iter()
            .partition(|open| is_open(&open.item_type));
    for open in cleared {
        let now_state = match listed.get(&open.item_type) {
            Some(SetupItemState::Locked) => SetupResolution::Locked,
            None => SetupResolution::NotListed,
            Some(SetupItemState::Done | SetupItemState::Open) => SetupResolution::Done,
        };
        operations.push(SetupOperation::Resolved {
            item_type: open.item_type,
            hours_open: hours_open(open.open_since),
            now: now_state,
        });
    }
    *notifications.setup_items_open = still_open;

    for item_type in listed.keys().filter(|t| is_open(t)) {
        if !notifications
            .setup_items_open
            .iter()
            .any(|o| o.item_type == *item_type)
        {
            notifications.setup_items_open.push(OpenSetupItem {
                item_type: *item_type,
                open_since: now,
            });
            operations.push(SetupOperation::Opened {
                item_type: *item_type,
            });
        }
    }

    let Some(trial) = trial else {
        return operations;
    };
    for open in &notifications.setup_items_open {
        if open.item_type.alerts_when_stuck()
            && now - open.open_since >= STUCK_AFTER
            && !notifications.setup_items_reported.contains(&open.item_type)
        {
            notifications.setup_items_reported.push(open.item_type);
            operations.push(SetupOperation::Stuck {
                item_type: open.item_type,
                plan: trial.plan,
                trial_end: trial.trial_end,
                hours_open: hours_open(open.open_since),
            });
        }
    }
    operations
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{
        billing::plans::get_enterprise_plan, setup::types::SetupOperationDiscriminants,
    };
    use strum::IntoDiscriminant;

    const INSTALL_DAEMON: SetupItemDiscriminants = SetupItemDiscriminants::InstallDaemon;
    const RUN_FIRST_SCAN: SetupItemDiscriminants = SetupItemDiscriminants::RunFirstScan;

    use SetupOperationDiscriminants::{Opened, Resolved, Stuck};

    /// Runs the sweep against one org's bookkeeping, starting at `start`.
    struct Org {
        notifications: OrgNotifications,
        start: DateTime<Utc>,
        trialing: bool,
    }

    impl Org {
        fn trialing() -> Self {
            Self {
                notifications: OrgNotifications::default(),
                start: crate::server::shared::clock::now(),
                trialing: true,
            }
        }

        fn paying() -> Self {
            Self {
                trialing: false,
                ..Self::trialing()
            }
        }

        /// The operations the sweep `hours` after the start reports, with `listed` open.
        fn at(
            &mut self,
            hours: i64,
            listed: &[SetupItemDiscriminants],
        ) -> Vec<SetupOperationDiscriminants> {
            self.sweep_at(hours, listed)
                .iter()
                .map(|op| op.discriminant())
                .collect()
        }

        fn sweep_at(
            &mut self,
            hours: i64,
            listed: &[SetupItemDiscriminants],
        ) -> Vec<SetupOperation> {
            let listed = listed.iter().map(|t| (*t, SetupItemState::Open)).collect();
            self.sweep_states(hours, &listed)
        }

        /// The operations the sweep `hours` after the start reports, with each step in `listed`
        /// in its state.
        fn sweep_states(
            &mut self,
            hours: i64,
            listed: &BTreeMap<SetupItemDiscriminants, SetupItemState>,
        ) -> Vec<SetupOperation> {
            let now = self.start + Duration::hours(hours);
            let trial = self.trialing.then(|| Trial {
                plan: get_enterprise_plan(),
                trial_end: now + Duration::days(10),
            });
            sweep(&mut self.notifications, listed, now, trial.as_ref())
        }
    }

    #[test]
    fn an_item_is_reported_opened_once_when_first_seen() {
        let mut org = Org::paying();
        let open = [INSTALL_DAEMON];
        assert_eq!(org.at(0, &open), [Opened]);
        assert!(org.at(1, &open).is_empty());
    }

    #[test]
    fn an_item_is_reported_stuck_at_24_hours_and_not_before() {
        let mut org = Org::trialing();
        let open = [INSTALL_DAEMON];
        org.at(0, &open);
        assert!(org.at(23, &open).is_empty());
        assert_eq!(org.at(24, &open), [Stuck]);
    }

    #[test]
    fn a_stuck_item_is_reported_once() {
        let mut org = Org::trialing();
        let open = [INSTALL_DAEMON];
        org.at(0, &open);
        org.at(24, &open);
        assert!(org.at(25, &open).is_empty());
        assert!(org.at(72, &open).is_empty());
    }

    /// Stuck is the trial nudge; an org off a trial is tracked open and resolved, never stuck.
    #[test]
    fn an_org_off_a_trial_is_never_reported_stuck() {
        let mut org = Org::paying();
        let open = [INSTALL_DAEMON];
        org.at(0, &open);
        assert!(org.at(48, &open).is_empty());
        assert_eq!(org.at(50, &[]), [Resolved]);
    }

    #[test]
    fn an_item_that_clears_is_resolved_with_its_hours_open() {
        let mut org = Org::paying();
        org.at(0, &[INSTALL_DAEMON]);
        let operations = org.sweep_at(5, &[]);
        assert!(matches!(
            operations.as_slice(),
            [SetupOperation::Resolved { hours_open: 5, item_type, now: SetupResolution::NotListed }] if *item_type == INSTALL_DAEMON
        ));
        assert!(org.notifications.setup_items_open.is_empty());
    }

    #[test]
    fn a_reopened_item_is_not_reported_stuck_again() {
        let mut org = Org::trialing();
        let open = [INSTALL_DAEMON];
        org.at(0, &open);
        org.at(24, &open);
        assert_eq!(org.at(30, &[]), [Resolved]);
        assert_eq!(org.at(31, &open), [Opened]);
        assert!(org.at(60, &open).is_empty());
    }

    /// Each step keeps its own clock: a second step opening later is reported a day after it
    /// opened, not with the first.
    #[test]
    fn each_item_is_timed_from_when_it_opened() {
        let mut org = Org::trialing();
        org.at(0, &[INSTALL_DAEMON]);
        assert_eq!(
            org.at(24, &[INSTALL_DAEMON, RUN_FIRST_SCAN]),
            [Opened, Stuck]
        );
        assert_eq!(org.at(48, &[INSTALL_DAEMON, RUN_FIRST_SCAN]), [Stuck]);
    }

    /// Bookkeeping holding a step a newer build wrote still reads the org's other steps, so the
    /// next sweep reports none of them Opened or Stuck again, and the newer step is written back.
    #[test]
    fn a_step_from_a_newer_build_reopens_nothing() {
        let mut org = Org::trialing();
        let open = [INSTALL_DAEMON];
        org.at(0, &open);
        assert_eq!(org.at(24, &open), [Stuck]);

        let newer = serde_json::json!({ "item_type": "FromANewerBuild", "open_since": org.start });
        let mut stored = serde_json::to_value(&org.notifications).unwrap();
        stored["setup_items_open"]
            .as_array_mut()
            .unwrap()
            .push(newer.clone());
        stored["setup_items_reported"]
            .as_array_mut()
            .unwrap()
            .push("FromANewerBuild".into());
        org.notifications = serde_json::from_value(stored).unwrap();

        assert!(org.at(25, &open).is_empty());
        let written = serde_json::to_value(&org.notifications).unwrap();
        assert!(
            written["setup_items_open"]
                .as_array()
                .unwrap()
                .contains(&newer)
        );
    }

    /// A later step is tracked open and resolved like a first step, and never reported stuck.
    #[test]
    fn a_later_step_opens_and_resolves_but_is_never_stuck() {
        let mut org = Org::trialing();
        let tags = [SetupItemDiscriminants::Tags];
        assert_eq!(org.at(0, &tags), [Opened]);
        assert!(org.at(48, &tags).is_empty());
        let done = BTreeMap::from([(SetupItemDiscriminants::Tags, SetupItemState::Done)]);
        assert!(matches!(
            org.sweep_states(49, &done).as_slice(),
            [SetupOperation::Resolved {
                now: SetupResolution::Done,
                ..
            }]
        ));
    }

    /// A step that leaves Open resolves with where it went: back to Locked, or off the list.
    #[test]
    fn a_step_resolves_with_the_state_it_went_to() {
        // InstallDaemon follows no step, so it never reads Locked; Tags follows RunFirstScan.
        const TAGS: SetupItemDiscriminants = SetupItemDiscriminants::Tags;
        let mut org = Org::paying();
        org.at(0, &[RUN_FIRST_SCAN, TAGS]);
        let after = BTreeMap::from([(TAGS, SetupItemState::Locked)]);
        let resolved: Vec<(SetupItemDiscriminants, SetupResolution)> = org
            .sweep_states(1, &after)
            .into_iter()
            .filter_map(|op| match op {
                SetupOperation::Resolved { item_type, now, .. } => Some((item_type, now)),
                _ => None,
            })
            .collect();
        assert_eq!(
            resolved,
            [
                (RUN_FIRST_SCAN, SetupResolution::NotListed),
                (TAGS, SetupResolution::Locked)
            ]
        );
    }

    /// A sweep event names its step and plan as single-level metadata fields.
    #[test]
    fn a_stuck_event_sends_its_step_as_flat_fields() {
        let operation = SetupOperation::Stuck {
            item_type: INSTALL_DAEMON,
            plan: get_enterprise_plan(),
            trial_end: crate::server::shared::clock::now(),
            hours_open: 24,
        };
        let sent = serde_json::to_value(operation.metadata()).unwrap();
        assert_eq!(sent["type"], "Stuck");
        assert_eq!(sent["item_type"], "InstallDaemon");
        assert!(sent["plan"]["type"].is_string());
        assert_eq!(sent["hours_open"], 24);
    }
}
