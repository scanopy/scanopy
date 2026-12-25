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
use crate::server::issues::types::{server_setup_path, troubleshoot_daemon_path};
use crate::server::organizations::r#impl::base::UseCase;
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
    /// The daemon the InstallDaemon step names: the oldest that has never connected, while none in
    /// the org has ([`DaemonHealth::pending_first_daemon`]).
    ///
    /// [`DaemonHealth::pending_first_daemon`]: crate::server::daemons::r#impl::api::DaemonHealth::pending_first_daemon
    pub pending_daemon_id: Option<Uuid>,
    /// The first daemon to connect, which runs the first scan.
    pub first_scan_daemon_id: Option<Uuid>,
    pub counts: SetupCounts,
    /// Some entity in the org holds a tag.
    pub has_tag_assignment: bool,
    /// Some service holds a tag of the org's application group.
    pub has_application_tag_assignment: bool,
    /// The org's Client group holds a live tag.
    pub has_client_tag: bool,
    /// What the org said it uses Scanopy for at signup. An MSP lists the ClientTags step.
    pub use_case: UseCase,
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

/// A license-plan org's own servers, as Scanopy Cloud records them.
#[derive(Debug, Clone, Copy, Default)]
pub struct LicenseServerFacts {
    /// The org is licensed and hasn't lapsed, so it is expected to run a server.
    pub expects_server: bool,
    /// A server has checked in with the key, or someone marked an air-gapped one running.
    pub running: bool,
    /// The server the InstallServer step names: the oldest that has never run, while none has
    /// ([`ServerHealth::pending_first_server`]).
    ///
    /// [`ServerHealth::pending_first_server`]: crate::server::servers::r#impl::health::ServerHealth::pending_first_server
    pub pending_server_id: Option<Uuid>,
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
    /// place, then the steps the org's intents or use case name, then the rest. Ties keep declaration order.
    /// Locks are unaffected, so a step moved up can still read Locked.
    pub fn list_rank(&self, item_type: SetupItemDiscriminants) -> u8 {
        use SetupItemDiscriminants as T;
        match item_type {
            T::InstallServer | T::InstallDaemon | T::RunFirstScan | T::OpenTopology => 1,
            _ if self.use_case.setup_items().contains(&item_type)
                || self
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
            Self::InstallServer {
                pending_server_id: Some(server_id),
            } => server_setup_path(*server_id),
            Self::InstallServer {
                pending_server_id: None,
            } => "?modal=server-setup".to_string(),
            Self::InstallDaemon {
                pending_daemon_id: Some(daemon_id),
            } => troubleshoot_daemon_path(*daemon_id, "setup"),
            Self::InstallDaemon {
                pending_daemon_id: None,
            }
            | Self::RunFirstScan { daemon_id: None } => "?modal=create-daemon#daemons".to_string(),
            Self::RunFirstScan {
                daemon_id: Some(daemon_id),
            } => format!("?daemon_ids={daemon_id}#discovery-scans"),
            Self::OpenTopology => "#topology".to_string(),
            // The questions' dialogs are the Setup tab's own, so they open over it.
            Self::AnswerReferralSource => "?modal=setup-referral-source#setup".to_string(),
            Self::AnswerProfile => "?modal=setup-profile#setup".to_string(),
            // The tag editor opens with the Client group chosen.
            Self::ClientTags => "?modal=tag-editor&tagGroup=Client#tags".to_string(),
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
    /// Every row this type can list, by the shapes its data takes: the first steps with their
    /// daemon or server and without. The ids are placeholders.
    pub fn sample_items(self) -> Vec<SetupItem> {
        match self {
            Self::InstallServer => vec![
                SetupItem::InstallServer {
                    pending_server_id: Some(Uuid::nil()),
                },
                SetupItem::InstallServer {
                    pending_server_id: None,
                },
            ],
            Self::InstallDaemon => vec![
                SetupItem::InstallDaemon {
                    pending_daemon_id: Some(Uuid::nil()),
                },
                SetupItem::InstallDaemon {
                    pending_daemon_id: None,
                },
            ],
            Self::RunFirstScan => vec![
                SetupItem::RunFirstScan {
                    daemon_id: Some(Uuid::nil()),
                },
                SetupItem::RunFirstScan { daemon_id: None },
            ],
            Self::OpenTopology => vec![SetupItem::OpenTopology],
            Self::AnswerReferralSource => vec![SetupItem::AnswerReferralSource],
            Self::AnswerProfile => vec![SetupItem::AnswerProfile],
            Self::ClientTags => vec![SetupItem::ClientTags],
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
    /// [`Self::live_done`] holds, Locked while the earlier step it follows is listed and not Done
    /// ([`Self::blocks`]), and Open otherwise.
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
        // A step is Locked only behind the earlier step it follows, while that step is on this
        // org's list and isn't Done, so it holds the action. A prerequisite the org doesn't list
        // leaves the step Open.
        let step = |applies: bool, item: SetupItem| {
            if !applies {
                return Vec::new();
            }
            let state = if self.is_done(ctx) {
                SetupItemState::Done
            } else if self.after().is_some_and(|after| after.blocks(ctx)) {
                SetupItemState::Locked
            } else {
                SetupItemState::Open
            };
            let fix_path = item.fix_path(ctx.application_tags_done());
            vec![SetupListEntry::new(item, state, fix_path)]
        };
        match self {
            // The first server's install, failed install or unconfirmed state shows on this step.
            T::InstallServer => step(
                ctx.license_server
                    .is_some_and(|s| s.expects_server || s.running),
                SetupItem::InstallServer {
                    pending_server_id: ctx.license_server.and_then(|s| s.pending_server_id),
                },
            ),
            // The first daemon's install, failed install or wait for its first connection shows on
            // this step, which leads to its troubleshooting.
            T::InstallDaemon => step(
                true,
                SetupItem::InstallDaemon {
                    pending_daemon_id: ctx.pending_daemon_id,
                },
            ),
            T::RunFirstScan => step(
                true,
                SetupItem::RunFirstScan {
                    daemon_id: ctx.first_scan_daemon_id,
                },
            ),
            // The topology views are a plan feature.
            T::OpenTopology => step(features.includes_topology(), SetupItem::OpenTopology),
            // Cloud only.
            T::AnswerReferralSource => step(ctx.cloud, SetupItem::AnswerReferralSource),
            T::AnswerProfile => step(ctx.cloud, SetupItem::AnswerProfile),
            // For an MSP, whose sites belong to its clients.
            T::ClientTags => step(
                ctx.use_case.setup_items().contains(&T::ClientTags)
                    && features.tagging
                    && ctx.can_write(Resource::Tag),
                SetupItem::ClientTags,
            ),
            T::ExploreViews => step(features.includes_topology(), SetupItem::ExploreViews),
            T::ApplicationTags => step(
                features.tagging && ctx.can_write(Resource::Tag),
                SetupItem::ApplicationTags,
            ),
            // The tutorial and the step it unlocks read the same; only the click differs. They are
            // one row and one count: the tutorial until it is done, then the step it unlocks.
            // Dependencies are drawn on the topology, so both need a plan with its views.
            T::DependencyTutorial => step(
                features.includes_topology()
                    && ctx.can_write(Resource::Dependency)
                    && !ctx.dependency_tutorial_done(),
                SetupItem::DependencyTutorial,
            ),
            T::Dependencies => step(
                features.includes_topology()
                    && ctx.can_write(Resource::Dependency)
                    && ctx.dependency_tutorial_done(),
                SetupItem::Dependencies,
            ),
            T::Tags => step(
                features.tagging && ctx.can_write(Resource::Tag),
                SetupItem::Tags,
            ),
            T::InviteTeam => step(
                ctx.plan.can_invite_users() && ctx.can_write(Resource::Member),
                SetupItem::InviteTeam,
            ),
            T::MultiSite => step(
                plan_allows_several_sites(&ctx.plan) && ctx.can_write(Resource::NewSite),
                SetupItem::MultiSite,
            ),
            T::ApiKeys => step(features.api_access, SetupItem::ApiKeys),
            T::Share => step(
                features.sharing && ctx.can_write(Resource::Share),
                SetupItem::Share,
            ),
        }
    }

    /// The earlier step this one follows, which holds the action while this one is Locked. Only
    /// a step can be named, so a step can't be locked on a fact the list can't act on.
    pub fn after(self) -> Option<SetupItemDiscriminants> {
        use SetupItemDiscriminants as T;
        match self {
            T::RunFirstScan => Some(T::InstallDaemon),
            T::OpenTopology | T::Tags | T::ApiKeys => Some(T::RunFirstScan),
            T::ExploreViews | T::ApplicationTags | T::DependencyTutorial | T::Share => {
                Some(T::OpenTopology)
            }
            // The first steps start the list, and the questions can be answered from the start.
            T::InstallServer
            | T::InstallDaemon
            | T::AnswerReferralSource
            | T::AnswerProfile
            | T::ClientTags
            | T::Dependencies
            | T::InviteTeam
            | T::MultiSite => None,
        }
    }

    /// Whether this step is Done: recorded, or shown done by the org's rows.
    fn is_done(self, ctx: &SetupContext) -> bool {
        ctx.has(self) || self.live_done(ctx)
    }

    /// Whether a step listed after this one waits on it: this step is on the org's list and isn't
    /// Done.
    pub fn blocks(self, ctx: &SetupContext) -> bool {
        !self.items(ctx).is_empty() && !self.is_done(ctx)
    }

    /// Whether the org's rows show this step done, which records it. `false` for the types a
    /// request records directly (the first connection, the first scan, the topology views, the
    /// answers).
    pub fn live_done(self, ctx: &SetupContext) -> bool {
        match self {
            Self::InstallServer => ctx.license_server.is_some_and(|s| s.running),
            Self::InstallDaemon
            | Self::RunFirstScan
            | Self::OpenTopology
            | Self::AnswerReferralSource
            | Self::AnswerProfile
            | Self::ExploreViews => false,
            Self::Tags => ctx.has_tag_assignment,
            Self::ApplicationTags => ctx.has_application_tag_assignment,
            Self::ClientTags => ctx.has_client_tag,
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
