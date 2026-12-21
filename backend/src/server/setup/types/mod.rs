//! The Setup list's steps and their metadata. Each step's state and list entry live in [`key`],
//! and its events in [`operation`].

mod key;
mod operation;

pub use key::*;
pub use operation::*;

use crate::server::organizations::r#impl::stored_list::StoredList;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use strum::{EnumIter, IntoStaticStr};
use strum_macros::EnumDiscriminants;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::server::{
    billing::types::base::BillingPlan,
    organizations::handlers::ReferralSource,
    shared::types::{
        Color, Icon,
        metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
    },
    shared::{concepts::Concept, entities::EntityDiscriminants},
};

/// One step of setting up Scanopy on the org's Setup list. Every step is about the whole org, so
/// its type is its identity.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, EnumDiscriminants)]
#[strum_discriminants(derive(
    crate::server::shared::telemetry::TelemetrySafe,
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
pub enum SetupItem {
    // First steps first. The aliases read the onboarding milestones they replace, which
    // `organizations.setup` was copied from.
    /// Installing the org's own server, for a license-plan org on Scanopy Cloud: its only step
    /// there, since the rest are worked on that server.
    #[schema(title = "InstallServer")]
    InstallServer {
        /// The org's oldest server that has never run, while none has. The step shows its
        /// install and leads to its setup dialog, in place of its ServerHealth Issue.
        pending_server_id: Option<Uuid>,
    },
    /// Installing a daemon.
    #[schema(title = "InstallDaemon")]
    #[strum_discriminants(serde(alias = "FirstDaemonRegistered"))]
    InstallDaemon {
        /// The org's oldest daemon that has never connected, while none has. The step shows its
        /// state and leads to its troubleshooting, in place of its DaemonHealth Issue.
        pending_daemon_id: Option<Uuid>,
    },
    /// The first scan.
    #[schema(title = "RunFirstScan")]
    #[strum_discriminants(serde(alias = "FirstDiscoveryCompleted"))]
    RunFirstScan {
        /// The first daemon to connect, which runs the first scan and whose progress the step
        /// shows. `None` while no daemon has connected, or once that daemon is deleted.
        daemon_id: Option<Uuid>,
    },
    /// Opening the topology.
    #[schema(title = "OpenTopology")]
    #[strum_discriminants(serde(alias = "FirstTopologyRebuild"))]
    OpenTopology,
    /// Asks how the org heard of Scanopy.
    #[schema(title = "AnswerReferralSource")]
    #[strum_discriminants(serde(alias = "ReferralSourceCompleted"))]
    AnswerReferralSource,
    /// Asks the user's role and company size.
    #[schema(title = "AnswerProfile")]
    #[strum_discriminants(serde(alias = "ProfileCompleted"))]
    AnswerProfile,
    /// Client tags, for an MSP: one per client it manages, in the Client group.
    #[schema(title = "ClientTags")]
    ClientTags,
    /// The topology's other views.
    #[schema(title = "ExploreViews")]
    ExploreViews,
    /// Application tags, which group services on the Application view.
    #[schema(title = "ApplicationTags")]
    ApplicationTags,
    /// The dependency tutorial, which opens until it is finished or a dependency exists. It reads
    /// as the Dependencies step it unlocks, so the user sees one step whose click changes.
    #[schema(title = "DependencyTutorial")]
    DependencyTutorial,
    /// Dependencies between services.
    #[schema(title = "Dependencies")]
    Dependencies,
    /// Tags on hosts.
    #[schema(title = "Tags")]
    Tags,
    /// Inviting members, on a plan with more than one seat.
    #[schema(title = "InviteTeam")]
    InviteTeam,
    /// A second site, on a plan with more than one.
    #[schema(title = "MultiSite")]
    MultiSite,
    /// A user API key, on a plan with API access.
    #[schema(title = "ApiKeys")]
    ApiKeys,
    /// A share link, on a plan with sharing.
    #[schema(title = "Share")]
    Share,
}

impl SetupItemDiscriminants {
    /// Whether this is one of the first steps: the ones without which Scanopy maps nothing, and a
    /// license-plan org's server, without which its key does nothing. The sidebar's Setup entry
    /// stands out while one is Open.
    pub fn is_first_step(self) -> bool {
        match self {
            Self::InstallServer | Self::InstallDaemon | Self::RunFirstScan | Self::OpenTopology => {
                true
            }
            Self::AnswerReferralSource
            | Self::AnswerProfile
            | Self::ClientTags
            | Self::ExploreViews
            | Self::ApplicationTags
            | Self::DependencyTutorial
            | Self::Dependencies
            | Self::Tags
            | Self::InviteTeam
            | Self::MultiSite
            | Self::ApiKeys
            | Self::Share => false,
        }
    }

    /// Whether the Setup sweep reports an Open step of this type opening and clearing, and on a
    /// trial, left open a day: the [first steps](Self::is_first_step).
    pub fn alerts_when_stuck(self) -> bool {
        self.is_first_step()
    }

    /// Whether a user can dismiss an Open step of this type from the Setup list. Dismissing
    /// records it in `organizations.setup`, so it reads as done for the whole org from then on.
    /// The [first steps](Self::is_first_step) can't be dismissed: a working install needs every
    /// one of them.
    pub fn dismissable(self) -> bool {
        !self.is_first_step()
    }

    /// The label of the button on the step's Setup row, which the Setup digest's link reads too.
    pub fn action_label(self) -> &'static str {
        match self {
            Self::InstallServer => "Set up server",
            Self::InstallDaemon => "Install a daemon",
            Self::RunFirstScan => "Run a discovery",
            Self::OpenTopology => "View Topology",
            Self::AnswerReferralSource | Self::AnswerProfile => "Answer",
            Self::ClientTags => "Add Client",
            Self::ExploreViews => "Switch Views",
            Self::ApplicationTags => "Get Started",
            // The same step to the user: the first opens the tutorial, the second (once the
            // tutorial is finished) the map where the dependency is made.
            Self::DependencyTutorial => "Learn how",
            Self::Dependencies => "Create Dependency",
            Self::Tags => "Tag a Host",
            Self::InviteTeam => "Invite Members",
            Self::MultiSite => "Add Site",
            Self::ApiKeys => "Create Key",
            Self::Share => "Create Share",
        }
    }

    /// Whether this step asks about the user rather than the network.
    pub fn is_question(self) -> bool {
        matches!(self, Self::AnswerReferralSource | Self::AnswerProfile)
    }

    /// Whether the app records this step through `POST /organizations/setup`: the dependency
    /// tutorial, finished in the browser with no request of its own the server could record it
    /// on, or a [`Self::dismissable`] step dismissed. Every other step is recorded where it
    /// happens, or from its live condition.
    pub fn recorded_by_client(self) -> bool {
        self == Self::DependencyTutorial || self.dismissable()
    }

    /// The types `values` names, read from stored JSON, each once. A value no type or alias
    /// matches (an onboarding milestone with no Setup step, or a step a newer build added) is kept
    /// unread and written back, so an older server saving the org doesn't drop a newer build's
    /// step, which the newer build would then record, and report, a second time.
    pub fn parse_recorded(values: Vec<serde_json::Value>) -> StoredList<Self> {
        let mut recorded = StoredList::<Self>::from_values(values);
        let mut seen = Vec::new();
        recorded.retain(|item_type| {
            let first = !seen.contains(item_type);
            seen.push(*item_type);
            first
        });
        recorded
    }
}

impl HasId for SetupItemDiscriminants {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl SetupItemDiscriminants {
    /// The entity or concept this step is about, whose icon and color it takes. `None` for a
    /// step about neither.
    fn subject(&self) -> Option<&'static dyn EntityMetadataProvider> {
        Some(match self {
            Self::InstallServer => &EntityDiscriminants::Organization,
            Self::InstallDaemon => &EntityDiscriminants::Daemon,
            Self::MultiSite => &EntityDiscriminants::Site,
            Self::RunFirstScan => &EntityDiscriminants::Discovery,
            Self::OpenTopology | Self::ExploreViews => &EntityDiscriminants::Topology,
            Self::AnswerProfile => &EntityDiscriminants::User,
            Self::ApplicationTags => &Concept::Application,
            Self::ClientTags => &Concept::Client,
            Self::DependencyTutorial | Self::Dependencies => &EntityDiscriminants::Dependency,
            Self::Tags => &EntityDiscriminants::Tag,
            Self::InviteTeam => &EntityDiscriminants::Invite,
            Self::ApiKeys => &EntityDiscriminants::UserApiKey,
            Self::Share => &EntityDiscriminants::Share,
            // A question about the person.
            Self::AnswerReferralSource => return None,
        })
    }
}

impl EntityMetadataProvider for SetupItemDiscriminants {
    fn color(&self) -> Color {
        self.subject().map_or(Color::Gray, |s| s.color())
    }

    fn icon(&self) -> Icon {
        self.subject()
            .map_or(Icon::MessageCircleQuestion, |s| s.icon())
    }
}

impl TypeMetadataProvider for SetupItemDiscriminants {
    fn name(&self) -> &'static str {
        match self {
            Self::InstallServer => "Install your server",
            Self::InstallDaemon => "Install a daemon",
            Self::RunFirstScan => "Run your first scan",
            Self::OpenTopology => "Open your network map",
            Self::AnswerReferralSource => "How did you hear about Scanopy?",
            Self::AnswerProfile => "Tell us about your role",
            Self::ClientTags => "Add your clients",
            Self::ExploreViews => "Switch topology views",
            Self::ApplicationTags => "Visualize your applications",
            Self::DependencyTutorial | Self::Dependencies => "Map a dependency",
            Self::Tags => "Assign your first tag",
            Self::InviteTeam => "Invite your team",
            Self::MultiSite => "Add another site",
            Self::ApiKeys => "Create an API key",
            Self::Share => "Share a network map",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::InstallServer => {
                "Install Scanopy on your own server with your license key. The step is done once the server checks in."
            }
            Self::InstallDaemon => {
                "The daemon scans your network and reports what it finds. Install it on a host on the network you want to map."
            }
            Self::RunFirstScan => "Your daemon is connected. Its first scan maps your network.",
            Self::OpenTopology => "See the hosts, subnets and links your scan found.",
            // The question is the whole row.
            Self::AnswerReferralSource | Self::AnswerProfile => "",
            Self::ClientTags => {
                "Create a tag for each client you manage. Tag each site with its client to list your sites under it."
            }
            Self::ExploreViews => "Switch the map to its layer 2, workloads or applications view.",
            Self::ApplicationTags => {
                "Tag a host or service with an application to see what makes it up as one group on the map."
            }
            Self::DependencyTutorial | Self::Dependencies => {
                "Record which services depend on which, and see the path requests take."
            }
            Self::Tags => {
                "Tag a host, service or other record. Tags group records by role, owner or environment, and filter every list."
            }
            Self::InviteTeam => {
                "Your plan includes more seats. Invite the people who run the network with you."
            }
            Self::MultiSite => "Your plan includes more sites. Add one for each location you scan.",
            Self::ApiKeys => "Read and update your inventory from scripts and other tools.",
            Self::Share => "Share a read-only link to a network map, or embed it in a wiki.",
        }
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "dismissable": self.dismissable(),
            "first_step": self.is_first_step(),
            "action_label": self.action_label(),
            "question": self.is_question(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `organizations.setup` was copied from `onboarding` as it was. Each milestone with a Setup
    /// step reads as that step, and the rest drop.
    #[test]
    fn onboarding_milestones_read_as_their_setup_items() {
        let stored = vec![
            json!("OrgCreated"),
            json!("OnboardingModalCompleted"),
            json!("FirstDaemonRegistered"),
            json!("FirstDiscoveryCompleted"),
            json!("FirstTopologyRebuild"),
            json!("ProfileCompleted"),
            json!("ReferralSourceCompleted"),
            json!("FirstTagCreated"),
            json!("DaemonPromptDismissed"),
            json!("InviteSent"),
        ];
        assert_eq!(
            *SetupItemDiscriminants::parse_recorded(stored),
            vec![
                SetupItemDiscriminants::InstallDaemon,
                SetupItemDiscriminants::RunFirstScan,
                SetupItemDiscriminants::OpenTopology,
                SetupItemDiscriminants::AnswerProfile,
                SetupItemDiscriminants::AnswerReferralSource,
            ]
        );
    }

    /// An org that recorded a step under its old name and again under its new one holds it once.
    #[test]
    fn an_item_recorded_under_both_names_is_kept_once() {
        let stored = vec![json!("FirstDaemonRegistered"), json!("InstallDaemon")];
        assert_eq!(
            *SetupItemDiscriminants::parse_recorded(stored),
            vec![SetupItemDiscriminants::InstallDaemon]
        );
    }

    /// The removed switch-or-router credential step, which an org may hold recorded, reads as no
    /// step: the Issue about an integration found with no credential took its place.
    #[test]
    fn the_removed_interface_credential_step_reads_as_no_step() {
        let stored = vec![json!("InterfaceCredential"), json!("Tags")];
        assert_eq!(
            *SetupItemDiscriminants::parse_recorded(stored),
            vec![SetupItemDiscriminants::Tags]
        );
    }

    /// Every step type survives a write and a read of the record.
    #[test]
    fn every_item_type_reads_back_as_written() {
        use strum::IntoEnumIterator;
        let all: Vec<SetupItemDiscriminants> = SetupItemDiscriminants::iter().collect();
        let stored = serde_json::to_value(&all).unwrap();
        let values: Vec<serde_json::Value> = serde_json::from_value(stored).unwrap();
        assert_eq!(*SetupItemDiscriminants::parse_recorded(values), all);
    }
}
