//! The Issues an org can have and their metadata. Each Issue's identity and list entry live in
//! [`key`], its priority in [`priority`], its events in [`operation`], the Issues list's grouping
//! and query in [`category`], and the Bell's summary in [`summary`].

mod category;
mod key;
mod operation;
mod priority;
mod summary;

pub use category::*;
pub use key::*;
pub use operation::*;
pub use priority::*;
pub use summary::*;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use strum::{EnumIter, IntoStaticStr};
use strum_macros::EnumDiscriminants;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    daemon::discovery::types::{
        base::DiscoveryTerminalReason,
        warnings::{DiscoveryWarning, DiscoveryWarningCode},
    },
    server::{
        auth::{
            access::{Action, Resource},
            middleware::auth::AuthenticatedEntity,
        },
        billing::types::base::BillingPlan,
        credentials::r#impl::types::CredentialIntegration,
        daemons::r#impl::api::DaemonHealth,
        shared::types::{
            Color, Icon,
            metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
        },
        shared::{
            entities::EntityDiscriminants,
            handlers::query::{OrderDirection, PaginationParams},
        },
    },
};

/// One problem on the org to fix. It stays open while its condition holds, and clears once the
/// condition clears.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, EnumDiscriminants)]
#[strum_discriminants(derive(
    Serialize,
    Deserialize,
    ToSchema,
    IntoStaticStr,
    EnumIter,
    Hash,
    Ord,
    PartialOrd
))]
// No `serialize_all`: the static string is the variant name, which is also the serde value, so the
// fixture id, the i18n key and `type` on the wire are one string.
#[serde(tag = "type")]
pub enum Issue {
    /// A daemon whose health isn't Healthy.
    #[schema(title = "DaemonHealth")]
    DaemonHealth {
        /// The daemon.
        daemon_id: Uuid,
        /// The daemon's name.
        name: String,
        /// The site the daemon scans.
        site_id: Uuid,
        /// The daemon's status, the most severe that applies.
        health: DaemonHealth,
    },
    /// An integration the latest scans found on hosts with no credential of it.
    #[schema(title = "UncoveredIntegration")]
    UncoveredIntegration {
        /// The integration a credential would add.
        integration: CredentialIntegration,
        /// The hosts running its service, which the create flow pre-assigns when the
        /// integration's credentials can only be pinned to hosts.
        host_ids: Vec<Uuid>,
        /// The sites those hosts are on, pre-assigned instead when its credentials can apply to
        /// a whole site.
        site_ids: Vec<Uuid>,
    },
    /// A credential with no site or host assignment that no discovery targets, so no daemon
    /// receives it.
    #[schema(title = "TargetlessCredential")]
    TargetlessCredential {
        /// The credential.
        credential_id: Uuid,
        /// The credential's name.
        name: String,
        /// The integration it authenticates.
        integration: CredentialIntegration,
    },
    /// A credential assigned to a daemon's own host, where nothing answered its integration in
    /// the latest run. The device it is for is another machine. Replaces the run's no-answer
    /// warnings for it there; a refusal stays a `RunWarnings` Issue, since a device that refused
    /// the credential is there and the credential's values are wrong.
    #[schema(title = "CredentialUnansweredOnDaemonHost")]
    CredentialUnansweredOnDaemonHost {
        /// The credential.
        credential_id: Uuid,
        /// The credential's name.
        name: String,
        /// The integration it authenticates.
        integration: CredentialIntegration,
        /// The daemon hosts it is assigned to where nothing answered.
        daemon_host_ids: Vec<Uuid>,
        /// Other hosts on those daemons' sites running the integration's service, which the fix
        /// assigns the credential to. Empty when no scan finds the service without a credential,
        /// or none found it.
        host_ids: Vec<Uuid>,
        /// The daemons' sites. The fix assigns the credential to them instead of `host_ids` when
        /// its type applies to a whole site.
        site_ids: Vec<Uuid>,
        /// The run warnings this Issue replaces: each address with what the attempt reported.
        warnings: Vec<DiscoveryWarning>,
    },
    /// A site with no daemon, once the org has connected one.
    #[schema(title = "SiteWithoutDaemon")]
    SiteWithoutDaemon {
        /// The site.
        site_id: Uuid,
        /// The site's name.
        name: String,
    },
    /// One warning code from a daemon's latest runs.
    #[schema(title = "RunWarnings")]
    RunWarnings {
        /// The daemon that ran the scans.
        daemon_id: Uuid,
        /// The daemon's name.
        daemon_name: String,
        /// The site the daemon scans.
        site_id: Uuid,
        /// The newest run that raised the code.
        discovery_id: Uuid,
        /// The scan that run belongs to, whose settings answer some codes. `None` for a run
        /// recorded before runs carried it.
        scan_id: Option<Uuid>,
        /// The warning code.
        code: DiscoveryWarningCode,
        /// Every warning of the code from the daemon's latest runs.
        warnings: Vec<DiscoveryWarning>,
    },
    /// A daemon's scans whose latest run ended the same way short of finishing.
    #[schema(title = "FailedScans")]
    FailedScans {
        /// The daemon that ran the scans.
        daemon_id: Uuid,
        /// The daemon's name.
        daemon_name: String,
        /// The site the daemon scans.
        site_id: Uuid,
        /// Why the runs ended.
        reason: DiscoveryTerminalReason,
        /// The scans, newest run first.
        scans: Vec<FailedScan>,
    },
    /// Hosts known only from other devices' reports, which the user may review.
    #[schema(title = "UnconfirmedHosts")]
    UnconfirmedHosts {
        /// The site the hosts are on.
        site_id: Uuid,
        /// The unconfirmed hosts on the site.
        count: u64,
    },
    /// Subnets known only from other devices' reports, which the user may review.
    #[schema(title = "UnconfirmedSubnets")]
    UnconfirmedSubnets {
        /// The site the subnets are on.
        site_id: Uuid,
        /// The unconfirmed subnets on the site.
        count: u64,
    },
}

/// A scan on an [`Issue::FailedScans`] row, and the run of it that didn't finish.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, PartialEq, Eq)]
pub struct FailedScan {
    /// The scan.
    pub scan_id: Uuid,
    /// The scan's name.
    pub name: String,
    /// The scan's latest run, which didn't finish.
    pub run_id: Uuid,
    /// The error the run ended with, if it has one.
    pub error: Option<String>,
    /// The scan's next run is a full scan again, because the full scan that didn't finish
    /// doesn't count.
    pub next_run_full: bool,
}

impl Issue {
    /// This Issue's identity across sweeps. An integration's hosts are keyed by its first host.
    pub fn key(&self) -> IssueKey {
        let issue_type = IssueDiscriminants::from(self);
        let entity = |entity_id: Uuid| IssueKey::Entity {
            issue_type,
            entity_id,
        };
        match self {
            Self::DaemonHealth { daemon_id, .. } => entity(*daemon_id),
            // The service groups found hosts by integration, so every UncoveredIntegration names
            // at least one host. The nil id only keeps the key total.
            Self::UncoveredIntegration { host_ids, .. } => {
                entity(host_ids.first().copied().unwrap_or_default())
            }
            Self::TargetlessCredential { credential_id, .. }
            | Self::CredentialUnansweredOnDaemonHost { credential_id, .. } => {
                entity(*credential_id)
            }
            Self::SiteWithoutDaemon { site_id, .. }
            | Self::UnconfirmedHosts { site_id, .. }
            | Self::UnconfirmedSubnets { site_id, .. } => entity(*site_id),
            Self::RunWarnings {
                daemon_id, code, ..
            } => IssueKey::RunWarning {
                daemon_id: *daemon_id,
                code: *code,
            },
            Self::FailedScans {
                daemon_id, reason, ..
            } => IssueKey::FailedScans {
                daemon_id: *daemon_id,
                reason: *reason,
            },
        }
    }

    /// What this Issue's fix is about, which the Issues list groups by: a run warning's code's
    /// category, else its type's.
    pub fn issue_category(&self) -> IssueCategory {
        match self {
            Self::RunWarnings { code, .. } => code
                .issue_category()
                .unwrap_or(IssueDiscriminants::RunWarnings.issue_category()),
            _ => IssueDiscriminants::from(self).issue_category(),
        }
    }

    /// How urgent this Issue is: its type's priority, except a daemon's, which follows its health.
    pub fn priority(&self) -> IssuePriority {
        match self {
            Self::DaemonHealth { health, .. } => health
                .issue_priority()
                .unwrap_or(IssueDiscriminants::DaemonHealth.priority()),
            _ => IssueDiscriminants::from(self).priority(),
        }
    }

    /// The sites this Issue is about. Empty for one about the whole org: a credential with no
    /// target.
    pub fn site_ids(&self) -> Vec<Uuid> {
        match self {
            Self::DaemonHealth { site_id, .. }
            | Self::SiteWithoutDaemon { site_id, .. }
            | Self::RunWarnings { site_id, .. }
            | Self::FailedScans { site_id, .. }
            | Self::UnconfirmedHosts { site_id, .. }
            | Self::UnconfirmedSubnets { site_id, .. } => vec![*site_id],
            Self::UncoveredIntegration { site_ids, .. }
            | Self::CredentialUnansweredOnDaemonHost { site_ids, .. } => site_ids.clone(),
            Self::TargetlessCredential { .. } => Vec::new(),
        }
    }

    /// The daemons, scans, credentials, hosts and sites this Issue names, each once, which the UI
    /// marks with the Issue's chip. A site is named only by an Issue about the site itself.
    pub fn entity_ids(&self) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = Vec::new();
        let mut add = |id: Uuid| {
            if !ids.contains(&id) {
                ids.push(id);
            }
        };
        match self {
            Self::DaemonHealth { daemon_id, .. } => add(*daemon_id),
            Self::UncoveredIntegration { host_ids, .. } => host_ids.iter().copied().for_each(add),
            Self::TargetlessCredential { credential_id, .. } => add(*credential_id),
            Self::CredentialUnansweredOnDaemonHost {
                credential_id,
                daemon_host_ids,
                ..
            } => {
                add(*credential_id);
                daemon_host_ids.iter().copied().for_each(add);
            }
            Self::SiteWithoutDaemon { site_id, .. }
            | Self::UnconfirmedHosts { site_id, .. }
            | Self::UnconfirmedSubnets { site_id, .. } => add(*site_id),
            Self::RunWarnings {
                daemon_id,
                scan_id,
                warnings,
                ..
            } => {
                add(*daemon_id);
                scan_id.iter().copied().for_each(&mut add);
                for warning in warnings {
                    let mut warning = warning.clone();
                    let slots = warning.entity_id_slots();
                    slots
                        .credential_id
                        .and_then(|id| *id)
                        .into_iter()
                        .for_each(&mut add);
                }
            }
            Self::FailedScans {
                daemon_id, scans, ..
            } => {
                add(*daemon_id);
                scans.iter().map(|s| s.scan_id).for_each(add);
            }
        }
        ids
    }

    /// Whether `entity` may read what this Issue is about. An Issue names a daemon, a site, a run
    /// or a credential, so it shows only to a reader of that resource on that Issue's site.
    pub fn readable_by(&self, entity: &AuthenticatedEntity) -> bool {
        let on_site = |resource, site_id: &Uuid| {
            entity
                .site_ids_for(resource, Action::Read)
                .contains(site_id)
        };
        match self {
            Self::DaemonHealth { site_id, .. } => on_site(Resource::Daemon, site_id),
            Self::SiteWithoutDaemon { site_id, .. } => on_site(Resource::Site, site_id),
            Self::RunWarnings { site_id, code, .. } => {
                on_site(Resource::Discovery, site_id)
                    && (!code.concerns_credential()
                        || entity.can(Resource::Credential, Action::Read))
            }
            Self::FailedScans { site_id, .. } => on_site(Resource::Discovery, site_id),
            Self::TargetlessCredential { .. } => entity.can(Resource::Credential, Action::Read),
            Self::UncoveredIntegration { site_ids, .. }
            | Self::CredentialUnansweredOnDaemonHost { site_ids, .. } => {
                entity.can(Resource::Credential, Action::Read)
                    && site_ids
                        .iter()
                        .any(|site_id| on_site(Resource::Host, site_id))
            }
            Self::UnconfirmedHosts { site_id, .. } => on_site(Resource::Host, site_id),
            Self::UnconfirmedSubnets { site_id, .. } => on_site(Resource::Subnet, site_id),
        }
    }
}

impl IssueDiscriminants {
    /// What an Issue type's fix is about. RunWarnings' own value is a fallback: each of its rows
    /// takes its code's category ([`Issue::issue_category`]).
    pub fn issue_category(self) -> IssueCategory {
        match self {
            Self::DaemonHealth | Self::SiteWithoutDaemon => IssueCategory::Daemons,
            Self::UncoveredIntegration
            | Self::TargetlessCredential
            | Self::CredentialUnansweredOnDaemonHost => IssueCategory::Credentials,
            Self::RunWarnings | Self::FailedScans => IssueCategory::Scans,
            Self::UnconfirmedHosts | Self::UnconfirmedSubnets => IssueCategory::Review,
        }
    }

    /// How urgent an Issue of this type is. A DaemonHealth row takes its health's priority
    /// ([`DaemonHealth::issue_priority`]); the type's own value is the most severe a daemon
    /// reaches, which applies where only the key is known (the reported list's re-email
    /// cooldown).
    pub fn priority(self) -> IssuePriority {
        match self {
            Self::FailedScans | Self::DaemonHealth => IssuePriority::Broken,
            Self::RunWarnings
            | Self::CredentialUnansweredOnDaemonHost
            | Self::SiteWithoutDaemon => IssuePriority::Degraded,
            Self::TargetlessCredential
            | Self::UncoveredIntegration
            | Self::UnconfirmedHosts
            | Self::UnconfirmedSubnets => IssuePriority::Improvement,
        }
    }

    /// The entity this type is about, whose icon and color it takes.
    fn subject(&self) -> EntityDiscriminants {
        match self {
            Self::DaemonHealth => EntityDiscriminants::Daemon,
            Self::UncoveredIntegration
            | Self::TargetlessCredential
            | Self::CredentialUnansweredOnDaemonHost => EntityDiscriminants::Credential,
            Self::SiteWithoutDaemon => EntityDiscriminants::Site,
            Self::RunWarnings | Self::FailedScans => EntityDiscriminants::Discovery,
            Self::UnconfirmedHosts => EntityDiscriminants::Host,
            Self::UnconfirmedSubnets => EntityDiscriminants::Subnet,
        }
    }
}

impl HasId for IssueDiscriminants {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for IssueDiscriminants {
    fn color(&self) -> Color {
        self.subject().color()
    }

    fn icon(&self) -> Icon {
        self.subject().icon()
    }
}

impl TypeMetadataProvider for IssueDiscriminants {
    fn name(&self) -> &'static str {
        match self {
            Self::DaemonHealth => "Daemon needs attention",
            Self::UncoveredIntegration => "Integration found with no credential",
            Self::TargetlessCredential => "Credential not used by any scan",
            Self::CredentialUnansweredOnDaemonHost => {
                "Credential assigned to the daemon's own machine"
            }
            Self::SiteWithoutDaemon => "Site has no daemon",
            Self::RunWarnings => "Scan left data missing",
            Self::FailedScans => "Scan didn't finish",
            Self::UnconfirmedHosts => "Review unconfirmed hosts",
            Self::UnconfirmedSubnets => "Review unconfirmed subnets",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::DaemonHealth => "The daemon can't scan until its status is fixed.",
            Self::UncoveredIntegration => {
                "Scans found this integration on your hosts. Add a credential to read what it reports."
            }
            Self::TargetlessCredential => {
                "No site, host or discovery uses this credential, so no daemon receives it. Assign it a target."
            }
            Self::CredentialUnansweredOnDaemonHost => {
                "Nothing on the machine the daemon runs on answered this credential, so it never reached a device there. Assign it to the host the device is on."
            }
            Self::SiteWithoutDaemon => "Nothing on this site is scanned until it has a daemon.",
            Self::RunWarnings => "The daemon's latest scan couldn't read part of your network.",
            Self::FailedScans => {
                "Physical links weren't drawn, because a scan draws them only when it finishes."
            }
            Self::UnconfirmedHosts => {
                "Other devices reported these hosts, and no scan has reached them yet. Confirm, merge or dismiss them."
            }
            Self::UnconfirmedSubnets => {
                "Other devices reported these subnets, and no scan has reached them yet. Confirm, merge or dismiss them."
            }
        }
    }

    /// The type's category. A RunWarnings row groups by its code's `issue_category`, so this one
    /// is only the type's fallback.
    fn category(&self) -> &'static str {
        self.issue_category().id()
    }

    /// `priority`: the type's [`IssuePriority`]. `daemon-healths.json` overrides it per status for
    /// DaemonHealth.
    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({ "priority": self.priority() })
    }
}
