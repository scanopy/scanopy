//! The Issues an org can have and their metadata. Each Issue's identity and list entry live in
//! [`key`], its priority in [`priority`], what clears it in [`fix`], its events in [`operation`],
//! the Issues list's grouping and query in [`category`], and the Bell's summary in [`summary`].

mod category;
mod detail;
mod fix;
mod key;
mod operation;
mod overrides;
mod priority;
mod samples;
mod subject;
mod summary;
mod target;

pub use category::*;
pub use detail::*;
pub use fix::*;
pub use key::*;
pub use operation::*;
pub use overrides::*;
pub use priority::*;
pub use samples::*;
pub use subject::*;
pub use summary::*;
pub use target::*;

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
        users::r#impl::permissions::UserOrgPermissions,
    },
};

/// One problem on the org to fix. It stays open while its condition holds, and clears once the
/// condition clears.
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
        /// The day its release stops being supported, for a Deprecated daemon.
        sunset: Option<DateTime<Utc>>,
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
        /// The scans whose latest runs raised the code, newest run first. Their settings answer
        /// some codes. A rescan, and a run recorded before runs carried their scan, add none.
        scan_ids: Vec<Uuid>,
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
    /// A Stripe-managed plan with no way to pay its next invoice: no card on file, no invoice
    /// billing and no quote out. Cloud only.
    #[schema(title = "MissingPaymentMethod")]
    MissingPaymentMethod {
        /// The next renewal, whose invoice has nothing to pay it.
        renews_at: DateTime<Utc>,
    },
    /// A trial with no way to pay once it ends: in its last 3 days on a Cloud plan, for its whole
    /// length on a license plan. A quote out doesn't silence it: the quote pays for nothing until
    /// it is accepted, and the trial ends without payment if it isn't. Cloud only.
    #[schema(title = "TrialEndingWithoutPayment")]
    TrialEndingWithoutPayment {
        /// When the trial ends.
        trial_end: DateTime<Utc>,
    },
    /// A license-plan trial with no card on file and a quote out that isn't accepted. Accepting
    /// the quote ends the trial and sends the first invoice; if nobody accepts it, the trial ends
    /// without payment and the license lapses. Its fix opens Billing, where Accept sits.
    #[schema(title = "TrialEndingWithQuote")]
    TrialEndingWithQuote {
        /// When the trial ends.
        trial_end: DateTime<Utc>,
    },
    /// A subscription whose card payment failed or whose invoice is overdue. Critical, not
    /// Deadline: Stripe retries a card on its own schedule and an invoice has no fixed cutoff, so no
    /// date says when the subscription stops. Cloud only.
    #[schema(title = "BillingPastDue")]
    BillingPastDue {},
    /// The server's license key runs out within 7 days, or ran out and is in its grace period.
    #[schema(title = "LicenseExpiring")]
    LicenseExpiring {
        /// When the license runs out and its grace period starts.
        expires_at: DateTime<Utc>,
        /// When the grace period ends and the server turns read-only.
        lockout_at: DateTime<Utc>,
    },
    /// The server's license key is in use on more servers than its plan covers. Each server past
    /// the limit is read-only, so a server that still holds a slot reports it.
    #[schema(title = "LicenseInstanceLimit")]
    LicenseInstanceLimit {
        /// The servers the key is active on, production or non-production, whichever is over.
        active: u32,
        /// The servers of that kind the key covers.
        limit: u32,
    },
    /// A licensed server whose status needs someone to act: its install failed or stalled, it stopped
    /// checking in, it is past the key's server limit, it runs an old release, or nobody confirmed an
    /// air-gapped one is running. Scanopy Cloud only, for a license-plan org.
    #[schema(title = "ServerHealth")]
    ServerHealth {
        /// The server.
        server_id: Uuid,
        /// The server's label.
        name: String,
        /// The server's status, the most severe that applies.
        health: crate::server::servers::r#impl::health::ServerHealth,
        /// For a server that stopped checking in: when its last entitlement runs out and it
        /// turns read-only.
        lockout_at: Option<DateTime<Utc>>,
    },
    /// The org's air-gapped key reaches the end of its paid period within 14 days. Scanopy Cloud
    /// only, for a license-plan org.
    #[schema(title = "AirGappedKeyExpiring")]
    AirGappedKeyExpiring {
        /// The end of the paid period.
        valid_through: DateTime<Utc>,
    },
    /// [`Self::AirGappedKeyExpiring`] for an org that pays by invoice: the renewal invoice is
    /// sent when the key runs out, and the renewed key, ready that day, runs until 30 days after
    /// the invoice's due date. Scanopy Cloud only, for a license-plan org.
    #[schema(title = "AirGappedRenewalInvoice")]
    AirGappedRenewalInvoice {
        /// The end of the paid period, when the renewal invoice is sent.
        valid_through: DateTime<Utc>,
    },
    /// A newer Scanopy release than the server runs. A self-hosted server reads it from its own
    /// release check; Scanopy Cloud reads it for a license-plan org from the release its server
    /// reported at its last check-in.
    #[schema(title = "UpgradeAvailable")]
    UpgradeAvailable {
        /// The release the server runs.
        #[schema(value_type = String, example = "0.18.0")]
        server_version: semver::Version,
        /// The newest release.
        #[schema(value_type = String, example = "0.19.0")]
        version: semver::Version,
        /// That release's page on the public changelog.
        release_notes_url: String,
    },
    /// Email is configured but can't be sent. Self-hosted only.
    #[schema(title = "EmailDeliveryFailing")]
    EmailDeliveryFailing {
        /// `SCANOPY_SMTP_PASSWORD` is still the setup wizard's placeholder.
        placeholder_password: bool,
        /// The error the most recent send failed with. `None` once a send succeeds.
        error: Option<String>,
    },
    /// `SCANOPY_PUBLIC_URL` isn't set, and the server is open at another address, so links it
    /// builds point at its localhost default. Self-hosted only.
    #[schema(title = "PublicUrlNotSet")]
    PublicUrlNotSet {
        /// The address links point at now.
        public_url: String,
        /// Email is on, so verification and password reset links point there too.
        email: bool,
        /// OIDC sign-in is on, so its callback points there too.
        oidc: bool,
    },
    /// The database password in `SCANOPY_DATABASE_URL` is `password`. Self-hosted only.
    #[schema(title = "DefaultDatabasePassword")]
    DefaultDatabasePassword {},
    /// The server is served over HTTPS and its session cookies aren't marked secure. Self-hosted
    /// only.
    #[schema(title = "InsecureSessionCookies")]
    InsecureSessionCookies {},
    /// Requests come through a proxy that sets `X-Forwarded-For` or `Forwarded`, and
    /// `SCANOPY_CLIENT_IP_SOURCE` isn't set, so the server reads the proxy's address as every
    /// client's. Self-hosted only.
    #[schema(title = "ClientIpSourceNotSet")]
    ClientIpSourceNotSet {},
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
    /// This Issue's identity across sweeps.
    pub fn key(&self) -> IssueKey {
        let issue_type = IssueDiscriminants::from(self);
        let entity = |entity_id: Uuid| IssueKey::Entity {
            issue_type,
            entity_id,
        };
        match self {
            Self::DaemonHealth { daemon_id, .. } => entity(*daemon_id),
            Self::ServerHealth { server_id, .. } => entity(*server_id),
            // One Issue per integration (`group_by_integration`), so the integration is its
            // identity. Its first host is not: two integrations can share it (GH #902).
            Self::UncoveredIntegration { integration, .. } => IssueKey::UncoveredIntegration {
                integration: *integration,
            },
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
            Self::MissingPaymentMethod { .. }
            | Self::TrialEndingWithoutPayment { .. }
            | Self::TrialEndingWithQuote { .. }
            | Self::BillingPastDue { .. }
            | Self::LicenseExpiring { .. }
            | Self::LicenseInstanceLimit { .. }
            | Self::AirGappedKeyExpiring { .. }
            | Self::AirGappedRenewalInvoice { .. }
            | Self::UpgradeAvailable { .. }
            | Self::EmailDeliveryFailing { .. }
            | Self::PublicUrlNotSet { .. }
            | Self::DefaultDatabasePassword { .. }
            | Self::InsecureSessionCookies { .. }
            | Self::ClientIpSourceNotSet { .. } => IssueKey::Org { issue_type },
        }
    }

    /// The date something stops working unless this Issue is fixed. Every Deadline Issue has one,
    /// and no other Issue does.
    pub fn deadline(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::TrialEndingWithoutPayment { trial_end }
            | Self::TrialEndingWithQuote { trial_end } => Some(*trial_end),
            Self::MissingPaymentMethod { renews_at } => Some(*renews_at),
            Self::LicenseExpiring { lockout_at, .. } => Some(*lockout_at),
            // Only a silent server runs out: it turns read-only when its last entitlement does.
            Self::ServerHealth {
                health: crate::server::servers::r#impl::health::ServerHealth::NotCheckingIn,
                lockout_at,
                ..
            } => *lockout_at,
            Self::ServerHealth { .. } => None,
            Self::AirGappedKeyExpiring { valid_through }
            | Self::AirGappedRenewalInvoice { valid_through } => Some(*valid_through),
            Self::DaemonHealth { sunset, .. } => *sunset,
            Self::UncoveredIntegration { .. }
            | Self::TargetlessCredential { .. }
            | Self::CredentialUnansweredOnDaemonHost { .. }
            | Self::SiteWithoutDaemon { .. }
            | Self::RunWarnings { .. }
            | Self::FailedScans { .. }
            | Self::UnconfirmedHosts { .. }
            | Self::UnconfirmedSubnets { .. }
            | Self::BillingPastDue { .. }
            | Self::LicenseInstanceLimit { .. }
            | Self::UpgradeAvailable { .. }
            | Self::EmailDeliveryFailing { .. }
            | Self::PublicUrlNotSet { .. }
            | Self::DefaultDatabasePassword { .. }
            | Self::InsecureSessionCookies { .. }
            | Self::ClientIpSourceNotSet { .. } => None,
        }
    }

    /// The status of a DaemonHealth Issue, which names it. `None` for every other Issue.
    pub fn daemon_health(&self) -> Option<DaemonHealth> {
        match self {
            Self::DaemonHealth { health, .. } => Some(*health),
            _ => None,
        }
    }

    /// The sites this Issue is about. Empty for one about the whole org: a credential with no
    /// target, the org's billing, the server's license and settings.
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
            Self::TargetlessCredential { .. }
            | Self::MissingPaymentMethod { .. }
            | Self::TrialEndingWithoutPayment { .. }
            | Self::TrialEndingWithQuote { .. }
            | Self::BillingPastDue { .. }
            | Self::LicenseExpiring { .. }
            | Self::LicenseInstanceLimit { .. }
            | Self::ServerHealth { .. }
            | Self::AirGappedKeyExpiring { .. }
            | Self::AirGappedRenewalInvoice { .. }
            | Self::UpgradeAvailable { .. }
            | Self::EmailDeliveryFailing { .. }
            | Self::PublicUrlNotSet { .. }
            | Self::DefaultDatabasePassword { .. }
            | Self::InsecureSessionCookies { .. }
            | Self::ClientIpSourceNotSet { .. } => Vec::new(),
        }
    }

    /// The entities whose page holds this Issue's fix, each once, which the UI marks with the
    /// Issue's chip. An Issue whose fix happens elsewhere marks none: a host found without a
    /// credential is fixed by a new credential, and an unconfirmed host already carries its
    /// Unconfirmed badge.
    pub fn fix_entity_ids(&self) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = Vec::new();
        let mut add = |id: Uuid| {
            if !ids.contains(&id) {
                ids.push(id);
            }
        };
        match self {
            Self::DaemonHealth { daemon_id, .. } => add(*daemon_id),
            Self::ServerHealth { server_id, .. } => add(*server_id),
            Self::TargetlessCredential { credential_id, .. }
            | Self::CredentialUnansweredOnDaemonHost { credential_id, .. } => add(*credential_id),
            Self::SiteWithoutDaemon { site_id, .. } => add(*site_id),
            // The credentials its warnings name. A warning about the network or a device is fixed
            // on neither the daemon nor the scan that reported it.
            Self::RunWarnings { warnings, .. } => {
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
            // Run again, or its settings changed, on the scan itself.
            Self::FailedScans { scans, .. } => scans.iter().map(|s| s.scan_id).for_each(add),
            Self::UncoveredIntegration { .. }
            | Self::UnconfirmedHosts { .. }
            | Self::UnconfirmedSubnets { .. }
            // About the org or the server, which no row in a list marks.
            | Self::MissingPaymentMethod { .. }
            | Self::TrialEndingWithoutPayment { .. }
            | Self::TrialEndingWithQuote { .. }
            | Self::BillingPastDue { .. }
            | Self::LicenseExpiring { .. }
            | Self::LicenseInstanceLimit { .. }
            | Self::AirGappedKeyExpiring { .. }
            | Self::AirGappedRenewalInvoice { .. }
            | Self::UpgradeAvailable { .. }
            | Self::EmailDeliveryFailing { .. }
            | Self::PublicUrlNotSet { .. }
            | Self::DefaultDatabasePassword { .. }
            | Self::InsecureSessionCookies { .. }
            | Self::ClientIpSourceNotSet { .. } => {}
        }
        ids
    }

    /// The daemon this Issue is about, whose installer the Issue emails reach along with the org's
    /// owner. `None` for an Issue about a credential, a site or the org.
    pub fn daemon_id(&self) -> Option<Uuid> {
        match self {
            Self::DaemonHealth { daemon_id, .. }
            | Self::RunWarnings { daemon_id, .. }
            | Self::FailedScans { daemon_id, .. } => Some(*daemon_id),
            Self::UncoveredIntegration { .. }
            | Self::TargetlessCredential { .. }
            | Self::CredentialUnansweredOnDaemonHost { .. }
            | Self::SiteWithoutDaemon { .. }
            | Self::UnconfirmedHosts { .. }
            | Self::UnconfirmedSubnets { .. }
            | Self::MissingPaymentMethod { .. }
            | Self::TrialEndingWithoutPayment { .. }
            | Self::TrialEndingWithQuote { .. }
            | Self::BillingPastDue { .. }
            | Self::LicenseExpiring { .. }
            | Self::LicenseInstanceLimit { .. }
            | Self::ServerHealth { .. }
            | Self::AirGappedKeyExpiring { .. }
            | Self::AirGappedRenewalInvoice { .. }
            | Self::UpgradeAvailable { .. }
            | Self::EmailDeliveryFailing { .. }
            | Self::PublicUrlNotSet { .. }
            | Self::DefaultDatabasePassword { .. }
            | Self::InsecureSessionCookies { .. }
            | Self::ClientIpSourceNotSet { .. } => None,
        }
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
            Self::MissingPaymentMethod { .. }
            | Self::TrialEndingWithoutPayment { .. }
            | Self::TrialEndingWithQuote { .. }
            | Self::BillingPastDue { .. } => entity.can(Resource::Billing, Action::Read),
            Self::ServerHealth { .. } => entity.can(Resource::Server, Action::Read),
            Self::LicenseExpiring { .. }
            | Self::LicenseInstanceLimit { .. }
            | Self::AirGappedKeyExpiring { .. }
            | Self::AirGappedRenewalInvoice { .. }
            | Self::UpgradeAvailable { .. } => entity.can(Resource::License, Action::Read),
            // No role runs the server, and on a self-hosted server the org's owner does.
            Self::EmailDeliveryFailing { .. }
            | Self::PublicUrlNotSet { .. }
            | Self::DefaultDatabasePassword { .. }
            | Self::InsecureSessionCookies { .. }
            | Self::ClientIpSourceNotSet { .. } => {
                entity.permissions() == Some(UserOrgPermissions::Owner)
            }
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
            Self::MissingPaymentMethod
            | Self::TrialEndingWithoutPayment
            | Self::TrialEndingWithQuote
            | Self::BillingPastDue
            | Self::LicenseExpiring
            | Self::LicenseInstanceLimit
            | Self::ServerHealth
            | Self::AirGappedKeyExpiring
            | Self::AirGappedRenewalInvoice
            | Self::UpgradeAvailable => IssueCategory::Account,
            Self::EmailDeliveryFailing
            | Self::PublicUrlNotSet
            | Self::DefaultDatabasePassword
            | Self::InsecureSessionCookies
            | Self::ClientIpSourceNotSet => IssueCategory::Server,
        }
    }

    /// Whether an Issue of this type is reported stuck, and sent in the Issue email, when it
    /// crosses its priority's threshold. The billing, license-date and release Issues aren't:
    /// Stripe, trial, license and release emails already send the live warning. The server limit
    /// and a licensed server's status are: no other email covers them, and a server past the
    /// limit or silent is, or soon turns, read-only. Scanopy Cloud's sweep reads each server's
    /// status for a license-plan org, and a self-hosted server's sweep reads the limit from its
    /// own license.
    /// Server Issues aren't: with email failing the email can't arrive, and the rest are settings
    /// the operator changes at the server.
    pub fn alerts(self) -> bool {
        match self {
            Self::DaemonHealth
            | Self::SiteWithoutDaemon
            | Self::UncoveredIntegration
            | Self::TargetlessCredential
            | Self::CredentialUnansweredOnDaemonHost
            | Self::RunWarnings
            | Self::FailedScans
            | Self::UnconfirmedHosts
            | Self::UnconfirmedSubnets
            | Self::LicenseInstanceLimit
            | Self::ServerHealth => true,
            Self::MissingPaymentMethod
            | Self::TrialEndingWithoutPayment
            | Self::TrialEndingWithQuote
            | Self::BillingPastDue
            | Self::LicenseExpiring
            | Self::AirGappedKeyExpiring
            | Self::AirGappedRenewalInvoice
            | Self::UpgradeAvailable
            | Self::EmailDeliveryFailing
            | Self::PublicUrlNotSet
            | Self::DefaultDatabasePassword
            | Self::InsecureSessionCookies
            | Self::ClientIpSourceNotSet => false,
        }
    }

    /// How urgent an Issue of this type is. A DaemonHealth row takes its health's priority
    /// ([`DaemonHealth::issue_priority`]); the type's own value is the most severe a daemon
    /// reaches, which applies where only the key is known (the reported list's re-email
    /// cooldown).
    pub fn priority(self) -> IssuePriority {
        match self {
            // A DaemonHealth or ServerHealth row takes its status's priority; the type's is the most
            // severe a status reaches.
            Self::FailedScans | Self::DaemonHealth | Self::ServerHealth => IssuePriority::Critical,
            Self::RunWarnings
            | Self::CredentialUnansweredOnDaemonHost
            | Self::SiteWithoutDaemon => IssuePriority::Degraded,
            Self::TargetlessCredential
            | Self::UncoveredIntegration
            | Self::UnconfirmedHosts
            | Self::UnconfirmedSubnets => IssuePriority::Improvement,
            Self::BillingPastDue => IssuePriority::Critical,
            // The server holding the slot keeps working; only the servers past the limit lock.
            Self::LicenseInstanceLimit => IssuePriority::Degraded,
            Self::EmailDeliveryFailing | Self::PublicUrlNotSet => IssuePriority::Degraded,
            // Everything works; the server is open to attack. A shared login rate limit lets one
            // client lock every user out, and auth logs can't name who signed in. An older release
            // lacks the security fixes in the newer ones.
            Self::DefaultDatabasePassword
            | Self::InsecureSessionCookies
            | Self::ClientIpSourceNotSet
            | Self::UpgradeAvailable => IssuePriority::Security,
            Self::MissingPaymentMethod
            | Self::TrialEndingWithoutPayment
            | Self::TrialEndingWithQuote
            | Self::LicenseExpiring
            | Self::AirGappedKeyExpiring
            | Self::AirGappedRenewalInvoice => IssuePriority::Deadline,
        }
    }

    /// The entity this type is about, whose icon and color it takes.
    fn subject(&self) -> EntityDiscriminants {
        match self {
            Self::DaemonHealth => EntityDiscriminants::Daemon,
            Self::ServerHealth => EntityDiscriminants::Server,
            Self::UncoveredIntegration
            | Self::TargetlessCredential
            | Self::CredentialUnansweredOnDaemonHost => EntityDiscriminants::Credential,
            Self::SiteWithoutDaemon => EntityDiscriminants::Site,
            Self::RunWarnings | Self::FailedScans => EntityDiscriminants::Discovery,
            Self::UnconfirmedHosts => EntityDiscriminants::Host,
            Self::UnconfirmedSubnets => EntityDiscriminants::Subnet,
            Self::MissingPaymentMethod
            | Self::TrialEndingWithoutPayment
            | Self::TrialEndingWithQuote
            | Self::BillingPastDue
            | Self::LicenseExpiring
            | Self::LicenseInstanceLimit
            | Self::AirGappedKeyExpiring
            | Self::AirGappedRenewalInvoice
            | Self::UpgradeAvailable
            | Self::EmailDeliveryFailing
            | Self::PublicUrlNotSet
            | Self::DefaultDatabasePassword
            | Self::InsecureSessionCookies
            | Self::ClientIpSourceNotSet => EntityDiscriminants::Organization,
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
            Self::MissingPaymentMethod => "Add a payment method before the subscription renews",
            Self::TrialEndingWithoutPayment => "Set up payment before the trial ends",
            Self::TrialEndingWithQuote => "Accept the quote before the trial ends",
            Self::BillingPastDue => "Payment past due",
            Self::LicenseExpiring => "Renew the license before the server turns read-only",
            Self::LicenseInstanceLimit => "License in use on too many servers",
            Self::ServerHealth => "Server needs attention",
            Self::AirGappedKeyExpiring => {
                "Set the renewed air-gapped key before its paid period ends"
            }
            Self::AirGappedRenewalInvoice => {
                "Set the renewed air-gapped key when the renewal invoice is sent"
            }
            Self::UpgradeAvailable => "Server upgrade available",
            Self::EmailDeliveryFailing => "Email isn't being sent",
            Self::PublicUrlNotSet => "Server address isn't set",
            Self::DefaultDatabasePassword => "Database uses the default password",
            Self::InsecureSessionCookies => "Session cookies aren't secure",
            Self::ClientIpSourceNotSet => "Client address source isn't set",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::DaemonHealth => "The daemon can't scan until its status is fixed.",
            Self::UncoveredIntegration => {
                "Scans found this integration on your hosts, and no credential lets a daemon read what it reports."
            }
            Self::TargetlessCredential => {
                "No site, host or discovery uses this credential, so no daemon receives it."
            }
            Self::CredentialUnansweredOnDaemonHost => {
                "Nothing on the machine the daemon runs on answered this credential, so it never reached a device there."
            }
            Self::SiteWithoutDaemon => "Nothing on this site is scanned until it has a daemon.",
            Self::RunWarnings => "The daemon's latest scan couldn't read part of your network.",
            Self::FailedScans => {
                "Physical links weren't drawn, because a scan draws them only when it finishes."
            }
            Self::UnconfirmedHosts => {
                "Other devices reported these hosts, and no scan has reached them yet."
            }
            Self::UnconfirmedSubnets => {
                "Other devices reported these subnets, and no scan has reached them yet."
            }
            Self::MissingPaymentMethod => {
                "Without a payment method, the subscription ends at the next renewal."
            }
            Self::TrialEndingWithoutPayment => {
                "Without a card on file or an accepted quote, the subscription ends with the trial."
            }
            Self::TrialEndingWithQuote => {
                "Accepting the quote sends the first invoice and keeps the license running. If it isn't accepted by the end of the trial, the license lapses."
            }
            Self::BillingPastDue => {
                "A card payment failed or an invoice is overdue, so the subscription is past due."
            }
            Self::LicenseExpiring => {
                "Once the license runs out, the server keeps running for 7 more days, then turns read-only."
            }
            Self::LicenseInstanceLimit => "Servers past the plan's limit are read-only.",
            Self::ServerHealth => {
                "A licensed server's install, check-ins or release need attention."
            }
            Self::AirGappedKeyExpiring => {
                "The key on the server carries its own end date. Download the renewed key from Settings and set it as SCANOPY_LICENSE_KEY."
            }
            Self::AirGappedRenewalInvoice => {
                "The key on the server carries its own end date. On that date the renewal invoice is sent and a renewed key is ready in Settings, valid until 30 days after the invoice's due date. Set it as SCANOPY_LICENSE_KEY and pay the invoice by its due date."
            }
            Self::UpgradeAvailable => "A newer Scanopy release is out.",
            Self::EmailDeliveryFailing => {
                "The server can't send email, so password resets, account verification and Issue alerts fail."
            }
            Self::PublicUrlNotSet => {
                "SCANOPY_PUBLIC_URL isn't set, so invites and Daemon Poll are blocked, and email links and OIDC sign-in point at its localhost default."
            }
            Self::DefaultDatabasePassword => {
                "PostgreSQL uses the password from Scanopy's install files, which anyone can look up."
            }
            Self::InsecureSessionCookies => {
                "The server is served over HTTPS, and its session cookies are also sent over plain HTTP."
            }
            Self::ClientIpSourceNotSet => {
                "Requests reach the server through a proxy, so every user shares one login rate limit, and auth logs show the proxy's address."
            }
        }
    }

    /// The type's category. A RunWarnings row groups by its code's `issue_category`, so this one
    /// is only the type's fallback.
    fn category(&self) -> &'static str {
        self.issue_category().id()
    }

    /// `priority`: the type's [`IssuePriority`]. `fix`: the type's [`IssueFix`].
    /// `daemon-healths.json` overrides `priority` and `fix` per status for DaemonHealth
    /// (`issue_priority`, `issue_fix`), and `discovery-terminal-reasons.json` overrides `fix` per
    /// reason for FailedScans (`issue_fix`).
    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "priority": self.priority(),
            "fix": self.fix(),
        })
    }
}

#[cfg(test)]
mod tests {
    use strum::IntoEnumIterator;

    use super::*;

    /// One Issue of `issue_type` when it has a date to carry, else `None`.
    fn dated(issue_type: IssueDiscriminants) -> Option<Issue> {
        let at = crate::server::shared::clock::now();
        match issue_type {
            IssueDiscriminants::TrialEndingWithoutPayment => {
                Some(Issue::TrialEndingWithoutPayment { trial_end: at })
            }
            IssueDiscriminants::MissingPaymentMethod => {
                Some(Issue::MissingPaymentMethod { renews_at: at })
            }
            IssueDiscriminants::LicenseExpiring => Some(Issue::LicenseExpiring {
                expires_at: at,
                lockout_at: at,
            }),
            IssueDiscriminants::AirGappedKeyExpiring => {
                Some(Issue::AirGappedKeyExpiring { valid_through: at })
            }
            IssueDiscriminants::AirGappedRenewalInvoice => {
                Some(Issue::AirGappedRenewalInvoice { valid_through: at })
            }
            IssueDiscriminants::TrialEndingWithQuote => {
                Some(Issue::TrialEndingWithQuote { trial_end: at })
            }
            _ => None,
        }
    }

    /// A Deadline Issue names the date something stops working, and only a Deadline Issue does.
    #[test]
    fn every_deadline_issue_has_a_date_and_no_other_does() {
        for issue_type in IssueDiscriminants::iter() {
            let deadline = issue_type.priority() == IssuePriority::Deadline;
            let date = dated(issue_type).and_then(|issue| issue.deadline());
            assert_eq!(deadline, date.is_some(), "{issue_type:?}");
        }
        assert_eq!(Issue::BillingPastDue {}.deadline(), None);

        // A daemon's Issue takes its status's priority, and a Deprecated one carries its sunset.
        let deprecated = Issue::DaemonHealth {
            daemon_id: Uuid::nil(),
            name: "edge-01".to_string(),
            site_id: Uuid::nil(),
            health: DaemonHealth::Deprecated,
            sunset: Some(crate::server::shared::clock::now()),
        };
        assert_eq!(deprecated.priority(), IssuePriority::Deadline);
        assert!(deprecated.deadline().is_some());

        // A server's Issue takes its status's priority, and only a silent server carries a date.
        use crate::server::servers::r#impl::health::ServerHealth;
        for health in ServerHealth::iter() {
            let issue = Issue::ServerHealth {
                server_id: Uuid::nil(),
                name: String::new(),
                health,
                lockout_at: Some(crate::server::shared::clock::now()),
            };
            assert_eq!(
                issue.priority() == IssuePriority::Deadline,
                issue.deadline().is_some(),
                "{health:?}"
            );
        }
    }
}
