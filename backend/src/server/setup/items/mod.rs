//! Each Setup step's condition, in one exhaustive match over facts gathered once.
//!
//! [`SetupItemDiscriminants::items`] is pure: [`SetupContext`] is a plain struct
//! [`super::service::SetupService::gather`] fills through each entity's service, so every arm is
//! tested from a hand-built context.

#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashSet};

use uuid::Uuid;

use super::types::{SetupItem, SetupItemDiscriminants, SetupItemState, SetupListEntry};
use crate::server::organizations::r#impl::intent::SignupIntent;
use crate::server::topology::types::views::TopologyView;
use crate::server::{auth::access::Resource, billing::types::base::BillingPlan};

/// Rows whose count completes a Setup step.
#[derive(Debug, Clone, Default)]
pub struct SetupCounts {
    pub dependencies: u64,
    pub user_api_keys: u64,
    pub shares: u64,
    pub members: u64,
    pub pending_invites: u64,
    /// The org's sites.
    pub sites: u64,
}

/// The facts every step's condition reads.
#[derive(Debug, Clone)]
pub struct SetupContext {
    /// The Setup types the org has done (`organizations.setup`).
    pub recorded: HashSet<SetupItemDiscriminants>,
    /// Some daemon was created and has never connected. Its AwaitingConnection Issue waits in the
    /// InstallDaemon step's place.
    pub has_daemon_awaiting_connection: bool,
    /// The first daemon to connect, which runs the first scan.
    pub first_scan_daemon_id: Option<Uuid>,
    pub counts: SetupCounts,
    /// Some entity in the org holds a tag.
    pub has_tag_assignment: bool,
    /// Some service holds a tag of the org's application group.
    pub has_application_tag_assignment: bool,
    pub plan: BillingPlan,
    /// Whether this is Scanopy Cloud. The two questions are asked only there.
    pub cloud: bool,
    /// What the signup wants Scanopy to do, which moves the steps it names up the list. Empty
    /// when never asked or skipped.
    pub intents: Vec<SignupIntent>,
    /// The resources the user may write. `None` in the sweep, which acts for the whole org and
    /// passes every write check.
    pub can_write: Option<BTreeSet<Resource>>,
    /// A license-plan org on Scanopy Cloud, whose app runs on its own server: installing that
    /// server is its only step. `None` for every other org.
    pub license_server: Option<LicenseServerFacts>,
}

/// A license-plan org's own server, as Scanopy Cloud sees it from its key.
#[derive(Debug, Clone, Copy, Default)]
pub struct LicenseServerFacts {
    /// Its online key is expected to check in: it is licensed and hasn't lapsed. An air-gapped
    /// key never checks in.
    pub expects_check_ins: bool,
    /// A server has checked in with the key.
    pub checked_in: bool,
}

impl SetupContext {
    fn has(&self, item_type: SetupItemDiscriminants) -> bool {
        self.recorded.contains(&item_type)
    }

    fn can_write(&self, resource: Resource) -> bool {
        self.can_write
            .as_ref()
            .is_none_or(|writable| writable.contains(&resource))
    }

    /// Where a type sorts in the list: the first steps (daemon, first scan, topology) keep their
    /// place, then the steps the org's intents name, then the rest. Ties keep declaration order.
    /// Locks are unaffected, so a step moved up can still read Locked.
    pub fn list_rank(&self, item_type: SetupItemDiscriminants) -> u8 {
        use SetupItemDiscriminants as T;
        match item_type {
            T::InstallServer | T::InstallDaemon | T::RunFirstScan | T::OpenTopology => 1,
            _ if self
                .intents
                .iter()
                .any(|intent| intent.setup_items().contains(&item_type)) =>
            {
                2
            }
            _ => 3,
        }
    }

    /// Whether the dependency tutorial is done, recorded or shown done by the org's rows.
    fn dependency_tutorial_done(&self) -> bool {
        use SetupItemDiscriminants as T;
        self.has(T::DependencyTutorial) || T::DependencyTutorial.live_done(self)
    }

    /// Whether the ApplicationTags step is done, recorded or shown done by the org's rows.
    fn application_tags_done(&self) -> bool {
        use SetupItemDiscriminants as T;
        self.has(T::ApplicationTags) || T::ApplicationTags.live_done(self)
    }
}

impl SetupItem {
    /// Where this step's fix happens in the app, as an app-relative query and fragment: the
    /// fragment names the tab, `modal` the dialog to open, and the rest the tab's list or topology
    /// params. The dependency steps open the Application view once application tags are done,
    /// and the Workloads view before.
    pub fn fix_path(&self, application_tags_done: bool) -> String {
        let dependency_view: &'static str = if application_tags_done {
            TopologyView::Application.into()
        } else {
            TopologyView::Workloads.into()
        };
        match self {
            Self::InstallServer => "?modal=server-setup".to_string(),
            Self::InstallDaemon | Self::RunFirstScan { daemon_id: None } => {
                "?modal=create-daemon#daemons".to_string()
            }
            Self::RunFirstScan {
                daemon_id: Some(daemon_id),
            } => format!("?daemon_ids={daemon_id}#discovery-scans"),
            Self::OpenTopology => "#topology".to_string(),
            // The questions' dialogs are the Setup tab's own, so they open over it.
            Self::AnswerReferralSource => "?modal=setup-referral-source#setup".to_string(),
            Self::AnswerProfile => "?modal=setup-profile#setup".to_string(),
            Self::ExploreViews => "?view_switcher_hint=true#topology".to_string(),
            Self::ApplicationTags => {
                let view: &'static str = TopologyView::Application.into();
                format!("?view={view}#topology")
            }
            Self::DependencyTutorial => {
                format!("?view={dependency_view}&dependency_tutorial=true#topology")
            }
            Self::Dependencies => format!("?view={dependency_view}#topology"),
            // The step needs a tag on an entity. Each host's Tags cell assigns one, and creates it
            // from a typed name when the org has none.
            Self::Tags => "#hosts".to_string(),
            Self::InviteTeam => "?modal=invite-user#users".to_string(),
            Self::MultiSite => "?modal=site-editor#sites".to_string(),
            Self::ApiKeys => "?modal=user-api-key#api-keys".to_string(),
            Self::Share => "?modal=topology-share#topology".to_string(),
        }
    }
}

impl SetupItemDiscriminants {
    /// Every row this type can list, by the shapes its data takes: RunFirstScan with its daemon and
    /// without. The daemon id is a placeholder.
    pub fn sample_items(self) -> Vec<SetupItem> {
        match self {
            Self::InstallServer => vec![SetupItem::InstallServer],
            Self::InstallDaemon => vec![SetupItem::InstallDaemon],
            Self::RunFirstScan => vec![
                SetupItem::RunFirstScan {
                    daemon_id: Some(Uuid::nil()),
                },
                SetupItem::RunFirstScan { daemon_id: None },
            ],
            Self::OpenTopology => vec![SetupItem::OpenTopology],
            Self::AnswerReferralSource => vec![SetupItem::AnswerReferralSource],
            Self::AnswerProfile => vec![SetupItem::AnswerProfile],
            Self::ExploreViews => vec![SetupItem::ExploreViews],
            Self::ApplicationTags => vec![SetupItem::ApplicationTags],
            Self::DependencyTutorial => vec![SetupItem::DependencyTutorial],
            Self::Dependencies => vec![SetupItem::Dependencies],
            Self::Tags => vec![SetupItem::Tags],
            Self::InviteTeam => vec![SetupItem::InviteTeam],
            Self::MultiSite => vec![SetupItem::MultiSite],
            Self::ApiKeys => vec![SetupItem::ApiKeys],
            Self::Share => vec![SetupItem::Share],
        }
    }

    /// Every fix path this type's rows can carry, without repeats. The frontend checks each against
    /// its tabs, modals and URL scopes, from the `setup-fix-paths.json` fixture.
    pub fn sample_fix_paths(self) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for item in self.sample_items() {
            for application_tags_done in [false, true] {
                let path = item.fix_path(application_tags_done);
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
        paths
    }
}

impl SetupItemDiscriminants {
    /// This type's entry for the org, or none when it doesn't apply to this org and user (a plan
    /// feature, Scanopy Cloud, a write permission). An entry is Done once recorded or once
    /// [`Self::live_done`] holds, Locked while its prerequisite isn't recorded, and Open
    /// otherwise.
    pub fn items(self, ctx: &SetupContext) -> Vec<SetupListEntry> {
        use SetupItemDiscriminants as T;
        let features = ctx.plan.features();
        // A license-plan org on Cloud lists its server and the two questions, since the rest of
        // its app runs on that server. No other org lists the server.
        let listed = match ctx.license_server {
            Some(_) => matches!(
                self,
                T::InstallServer | T::AnswerReferralSource | T::AnswerProfile
            ),
            None => self != T::InstallServer,
        };
        if !listed {
            return Vec::new();
        }
        let step = |applies: bool, locked: bool, item: SetupItem| {
            if !applies {
                return Vec::new();
            }
            let state = if ctx.has(self) || self.live_done(ctx) {
                SetupItemState::Done
            } else if locked {
                SetupItemState::Locked
            } else {
                SetupItemState::Open
            };
            let fix_path = item.fix_path(ctx.application_tags_done());
            vec![SetupListEntry::new(item, state, fix_path)]
        };
        match self {
            T::InstallServer => step(
                ctx.license_server
                    .is_some_and(|s| s.expects_check_ins || s.checked_in),
                false,
                SetupItem::InstallServer,
            ),
            // A daemon created and never connected is an AwaitingConnection Issue, which waits
            // in this step's place.
            T::InstallDaemon => step(
                true,
                ctx.has_daemon_awaiting_connection,
                SetupItem::InstallDaemon,
            ),
            T::RunFirstScan => step(
                true,
                !ctx.has(T::InstallDaemon),
                SetupItem::RunFirstScan {
                    daemon_id: ctx.first_scan_daemon_id,
                },
            ),
            // The topology views are a plan feature.
            T::OpenTopology => step(
                features.includes_topology(),
                !ctx.has(T::RunFirstScan),
                SetupItem::OpenTopology,
            ),
            // Cloud only. Questions are never locked: they can be answered from the start.
            T::AnswerReferralSource => step(ctx.cloud, false, SetupItem::AnswerReferralSource),
            T::AnswerProfile => step(ctx.cloud, false, SetupItem::AnswerProfile),
            T::ExploreViews => step(
                features.includes_topology(),
                !ctx.has(T::OpenTopology),
                SetupItem::ExploreViews,
            ),
            T::ApplicationTags => step(
                features.tagging && ctx.can_write(Resource::Tag),
                !ctx.has(T::OpenTopology),
                SetupItem::ApplicationTags,
            ),
            // The tutorial and the step it unlocks read the same; only the click differs. They are
            // one row and one count: the tutorial until it is done, then the step it unlocks.
            // Dependencies are drawn on the topology, so both need a plan with its views.
            T::DependencyTutorial => step(
                features.includes_topology()
                    && ctx.can_write(Resource::Dependency)
                    && !ctx.dependency_tutorial_done(),
                !ctx.has(T::OpenTopology),
                SetupItem::DependencyTutorial,
            ),
            T::Dependencies => step(
                features.includes_topology()
                    && ctx.can_write(Resource::Dependency)
                    && ctx.dependency_tutorial_done(),
                false,
                SetupItem::Dependencies,
            ),
            T::Tags => step(
                features.tagging && ctx.can_write(Resource::Tag),
                !ctx.has(T::RunFirstScan),
                SetupItem::Tags,
            ),
            T::InviteTeam => step(
                ctx.plan.can_invite_users() && ctx.can_write(Resource::Member),
                false,
                SetupItem::InviteTeam,
            ),
            T::MultiSite => step(
                plan_allows_several_sites(&ctx.plan) && ctx.can_write(Resource::NewSite),
                false,
                SetupItem::MultiSite,
            ),
            T::ApiKeys => step(
                features.api_access,
                !ctx.has(T::RunFirstScan),
                SetupItem::ApiKeys,
            ),
            T::Share => step(
                features.sharing && ctx.can_write(Resource::Share),
                !ctx.has(T::OpenTopology),
                SetupItem::Share,
            ),
        }
    }

    /// Whether the org's rows show this step done, which records it. `false` for the types a
    /// request records directly (the first connection, the first scan, the topology views, the
    /// answers).
    pub fn live_done(self, ctx: &SetupContext) -> bool {
        match self {
            Self::InstallServer => ctx.license_server.is_some_and(|s| s.checked_in),
            Self::InstallDaemon
            | Self::RunFirstScan
            | Self::OpenTopology
            | Self::AnswerReferralSource
            | Self::AnswerProfile
            | Self::ExploreViews => false,
            Self::Tags => ctx.has_tag_assignment,
            Self::ApplicationTags => ctx.has_application_tag_assignment,
            // A dependency made without the tutorial means it isn't needed.
            Self::DependencyTutorial | Self::Dependencies => ctx.counts.dependencies > 0,
            Self::InviteTeam => ctx.counts.members > 1 || ctx.counts.pending_invites > 0,
            Self::MultiSite => ctx.counts.sites > 1,
            Self::ApiKeys => ctx.counts.user_api_keys > 0,
            Self::Share => ctx.counts.shares > 0,
        }
    }
}

/// Whether the plan holds more than one site, included or bought.
fn plan_allows_several_sites(plan: &BillingPlan) -> bool {
    plan.site_limit().is_none_or(|included| included > 1) || plan.config().site_cents.is_some()
}
