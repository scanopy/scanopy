use super::install_command::InstallCommandTarget;
use crate::server::{
    auth::r#impl::{base::PendingSiteSetup, oidc::OidcProviderMetadata},
    billing::types::base::{
        BillingInvoice, BillingPlan, CancelReason, LimitSource, LimitType, SaveOffer,
    },
    credentials::r#impl::types::serialize_secret_value,
    license::types::LicenseKeyType,
    organizations::r#impl::{
        base::UseCase,
        inactivity::{InactivityDeletionCancelReason, InactivityNotice},
        intent::SignupIntent,
    },
    services::r#impl::definitions::ServiceDefinition,
    shared::{
        api_key_common::ApiKeyType,
        telemetry::{Disclosed, Redacted, Withheld},
    },
};
use chrono::{DateTime, Utc};
use email_address::EmailAddress;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use stripe_billing::{CancellationDetailsFeedback, CancellationDetailsReason, SubscriptionStatus};
use strum::EnumIter;
use strum_macros::EnumDiscriminants;
use uuid::Uuid;

/// The level an event logs at. Each operation type picks one per variant by this rule, so the
/// log's levels mean the same thing whichever event wrote them.
#[derive(Debug, Clone, Copy, Serialize)]
pub enum EventLogLevel {
    /// Scanopy failed to do its own job, and someone at Scanopy has to fix it.
    Error,
    /// Something went wrong for a customer that won't fix itself, or an auth attempt worth a look.
    Warn,
    /// An expected state change or user action.
    Info,
    /// High-volume routine telemetry.
    Debug,
    Trace,
}

/// Semantic color for an event's log label. The logging subscriber maps this
/// to an ANSI background-color badge with white text. Only the
/// create/update/delete distinction is meaningful (green/blue/red); everything
/// else — telemetry, auth, billing, lifecycle — is `Neutral`, so operation
/// types opt in via `Operation::log_color` rather than mapping every variant.
#[derive(Debug, Clone, Copy)]
pub enum LabelColor {
    Green,
    Blue,
    Red,
    Neutral,
}

impl LabelColor {
    /// ANSI SGR params (bright background `;` bright-white foreground), without
    /// the escape framing.
    pub fn ansi_code(self) -> &'static str {
        match self {
            LabelColor::Green => "42;97",
            LabelColor::Blue => "44;97",
            LabelColor::Red => "41;97",
            LabelColor::Neutral => "40;97",
        }
    }
}

/// Authentication method for user-flow auth events. API-key auth lives on
/// dedicated variants (`RotateKey`, `ApiKeyAuthFailed`) — not here.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    Hash,
)]
#[serde(tag = "type")]
pub enum AuthMethod {
    Password,
    Oidc(OidcProviderMetadata),
}

/// Struct used for operations where an email + token is used: email verification, password reset.
#[derive(crate::server::shared::telemetry::TelemetrySafe, Debug, Clone, Serialize, Deserialize)]
pub struct EmailAndToken {
    pub email: EmailAddress,
    /// Anyone holding the token can verify the address or reset the password, and events are
    /// logged as JSON, so it serializes as the redacted sentinel. The email subscriber reads it
    /// in memory with `expose_secret`.
    #[serde(serialize_with = "serialize_secret_value")]
    #[telemetry(reason = "serializes as the redacted sentinel, never the token")]
    pub token: SecretString,
}

/// `SecretString` has no `PartialEq`, so compare the exposed tokens explicitly.
impl PartialEq for EmailAndToken {
    fn eq(&self, other: &Self) -> bool {
        self.email == other.email && self.token.expose_secret() == other.token.expose_secret()
    }
}

impl Eq for EmailAndToken {}

#[derive(
    strum::IntoStaticStr,
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    strum::Display,
    EnumDiscriminants,
)]
#[serde(tag = "type")]
#[strum(serialize_all = "snake_case")]
#[strum_discriminants(derive(
    Hash,
    EnumIter,
    strum::Display,
    strum::AsRefStr,
    Serialize,
    Deserialize,
))]
// `OrgCreated` carries the signup's first touch. An org is created once, so boxing it to shrink every
// other auth event isn't worth the indirection at each construction site.
#[allow(clippy::large_enum_variant)]
pub enum AuthOperation {
    // User Auth
    Register {
        method: AuthMethod,
        // If None, user was invited or OIDC and email verification is not required
        email_and_token: Option<EmailAndToken>,
    },
    LoginSuccess {
        method: AuthMethod,
        via_register_flow: bool,
    },
    LoginFailed {
        method: AuthMethod,
        /// `None` when an OIDC provider failed before naming an address, or named none.
        attempted_email: Option<EmailAddress>,
        /// Why it failed, as the user was told. Log only: never serialized, so it reaches
        /// neither the JSON line nor PostHog.
        #[serde(skip)]
        reason: String,
        /// Earlier failures had locked the account, so the password was not checked.
        #[serde(default)]
        locked_out: bool,
    },
    PasswordResetRequested {
        email_and_token: EmailAndToken,
    },
    PasswordResetCompleted,
    PasswordChanged {
        had_password: bool,
        email: EmailAddress,
        timestamp: DateTime<Utc>,
    },
    EmailVerified,
    OidcLinked {
        email: EmailAddress,
        provider: OidcProviderMetadata,
    },
    OidcUnlinked {
        email: EmailAddress,
        provider: OidcProviderMetadata,
    },
    EmailVerificationRequested {
        email_and_token: EmailAndToken,
    },
    EmailChangeRequested {
        email_and_token: EmailAndToken,
    },
    EmailChanged {
        old_email: EmailAddress,
        new_email: EmailAddress,
    },
    LoggedOut,
    /// A signup created an organization. `OrgSetupService` gives it its setup data in reaction.
    OrgCreated {
        /// Typed by the user.
        org_name: Redacted<String>,
        /// The plan the org starts on: the license-resolved plan on a self-hosted server. `None` on
        /// cloud, where an org has no plan until checkout.
        #[serde(default)]
        plan: Option<BillingPlan>,
        use_case: UseCase,
        /// What the signup wants Scanopy to do. `None` when not asked, empty when skipped.
        #[serde(default)]
        intents: Option<Vec<SignupIntent>>,
        /// The text typed for "Something else" as an intent.
        #[serde(default)]
        intent_other: Redacted<Option<String>>,
        /// The first site requested at signup. `None` for a self-hosted license buyer.
        #[serde(default)]
        site: Option<PendingSiteSetup>,
        /// Where the signup first came from. `None` when the browser didn't know.
        #[serde(default)]
        first_touch: Option<crate::server::auth::r#impl::base::FirstTouch>,
    },

    // Api Key Auth
    RotateKey {
        api_key_id: Uuid,
        key_type: ApiKeyType,
    },
    ApiKeyAuthFailed {
        key_type: ApiKeyType,
        reason: ApiKeyAuthFailureReason,
        /// The start of the key presented. Sent as `has_key_prefix`.
        key_prefix: Withheld<String>,
    },
}

/// Why an API key was refused. Serialized as the snake_case strings the event carried before
/// it was typed.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    Hash,
    strum::Display,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ApiKeyAuthFailureReason {
    /// No key matches the one presented.
    InvalidKey,
    /// A daemon presented another daemon's key.
    DaemonMismatch,
    /// The key is past its expiry date.
    Expired,
    /// The key was turned off.
    Disabled,
}

#[derive(
    strum::IntoStaticStr,
    Debug,
    Clone,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    Hash,
    strum::Display,
    EnumDiscriminants,
)]
#[strum(serialize_all = "snake_case")]
#[strum_discriminants(derive(
    Hash,
    EnumIter,
    strum::Display,
    strum::AsRefStr,
    Serialize,
    Deserialize,
))]
pub enum EntityOperation {
    Get,
    GetAll,
    Created,
    /// Always says why: an update has to name its reason.
    Updated {
        reason: UpdateReason,
    },
    /// Always says why: a delete has to name its reason.
    Deleted {
        reason: DeletionReason,
    },
}

/// Why an entity was deleted. Every Deleted event carries one, and every delete names it, so a subscriber can tell a person's delete from one discovery made
/// and say what took a port or removed a guest.
///
/// A variant one entity type uses is named after it (`ServiceIdentifiedAs`); one several types
/// use takes `Entity` (`EntityRequested`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, strum::IntoStaticStr)]
#[serde(tag = "type")]
#[strum(serialize_all = "snake_case")]
pub enum DeletionReason {
    /// A person or an API key asked for it.
    EntityRequested,
    /// Another service answered on its ports and took them.
    ServicePortsHandedOver {
        to_service_id: Uuid,
        to: Box<dyn ServiceDefinition>,
    },
    /// Nothing answered on its ports past the site's stale window.
    ServicePortsReleased,
    /// A service claimed the ports Unclaimed Open Ports held.
    ServiceOpenPortsReclaimed {
        to_service_id: Uuid,
        by: Box<dyn ServiceDefinition>,
    },
    /// A generic container placeholder, now identified as this service.
    ServiceIdentifiedAs { service_id: Uuid },
    /// Its runtime or hypervisor listed its guests in full and no longer has it: a container
    /// service or a VM host.
    EntityGuestNoLongerListed { parent_service_id: Uuid },
    /// The runtime or hypervisor running it was deleted: a container service or a VM host.
    EntityVirtualizerDeleted { virtualizer_service_id: Uuid },
    /// The host it ran on was deleted.
    ServiceHostDeleted { host_id: Uuid },
    /// Merged into another host: discovery found the two to be the same device, or a person
    /// merged them. `proven_by` holds the addresses discovery found both answering on, and is
    /// empty for a person's merge.
    HostMergedInto {
        host_id: Uuid,
        #[serde(default)]
        proven_by: Vec<IpAddr>,
    },
    /// An assumed range found inside another range, and merged into it.
    SubnetMergedInto { subnet_id: Uuid },
    /// A second row for one port, merged into the row that stays.
    InterfaceMergedInto { interface_id: Uuid },
    /// A complete reading of what it belonged to no longer has it: an interface a full ifTable
    /// walk didn't return, a binding a broader one replaced.
    EntityNoLongerReported,
    /// A newer record replaced it: a binding, a discovery, a daemon's API key.
    EntitySuperseded,
    /// Someone followed it.
    InviteConsumed,
    /// It passed its expiry unused.
    InviteExpired,
    /// Its organization was deleted.
    EntityOrganizationDeleted,
    /// None of its users signed in for 24 months, and every user was emailed notice first.
    OrganizationInactive,
    /// Capturing its rows failed, so the empty snapshot was removed.
    SnapshotCaptureFailed { error: String },
}

impl DeletionReason {
    /// The level of the delete's log line. `Error` for a delete that cleans up after a failure,
    /// where the line is the only record of it.
    pub fn log_level(&self) -> EventLogLevel {
        match self {
            Self::SnapshotCaptureFailed { .. } => EventLogLevel::Error,
            _ => EventLogLevel::Info,
        }
    }

    /// The reason as the end of a sentence about the deleted entity: "deleted: <this>".
    pub fn describe(&self) -> String {
        match self {
            Self::EntityRequested => "requested".to_string(),
            Self::ServicePortsHandedOver { to_service_id, to } => {
                format!("its ports were taken by {} ({to_service_id})", to.name())
            }
            Self::ServicePortsReleased => {
                "its ports went unanswered past the site's stale window".to_string()
            }
            Self::ServiceOpenPortsReclaimed { to_service_id, by } => {
                format!("its ports were claimed by {} ({to_service_id})", by.name())
            }
            Self::ServiceIdentifiedAs { service_id } => {
                format!("identified as service {service_id}")
            }
            Self::EntityGuestNoLongerListed { parent_service_id } => {
                format!("service {parent_service_id} no longer runs it")
            }
            Self::EntityVirtualizerDeleted {
                virtualizer_service_id,
            } => format!("service {virtualizer_service_id}, which ran it, was deleted"),
            Self::ServiceHostDeleted { host_id } => {
                format!("host {host_id}, which it ran on, was deleted")
            }
            Self::HostMergedInto { host_id, proven_by } if proven_by.is_empty() => {
                format!("merged into host {host_id}")
            }
            Self::HostMergedInto { host_id, proven_by } => format!(
                "merged into host {host_id}, the same device at {}",
                join(proven_by)
            ),
            Self::SubnetMergedInto { subnet_id } => format!("merged into subnet {subnet_id}"),
            Self::InterfaceMergedInto { interface_id } => {
                format!("merged into interface {interface_id}")
            }
            Self::EntityNoLongerReported => "no longer reported".to_string(),
            Self::EntitySuperseded => "superseded by a newer record".to_string(),
            Self::InviteConsumed => "it was used".to_string(),
            Self::InviteExpired => "it expired unused".to_string(),
            Self::EntityOrganizationDeleted => "its organization was deleted".to_string(),
            Self::OrganizationInactive => "none of its users signed in for 24 months".to_string(),
            Self::SnapshotCaptureFailed { error } => format!("capturing its rows failed: {error}"),
        }
    }
}

/// Why an entity was updated. Every Updated event carries one, and every update names it, so the
/// log says what made the change and a subscriber can tell a person's edit from discovery's.
/// Named like [`DeletionReason`]: after the one entity type that uses a variant, or `Entity` for
/// several.
///
/// `error` fields hold the failure's text for the log line. Entity events send PostHog only ids
/// ([`EntityMetadata`](super::operations)), so none of this leaves the server.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(tag = "type")]
pub enum UpdateReason {
    /// A person or an API key edited it.
    EntityRequested,
    /// Its tags changed. The tag service publishes this for every tagged entity.
    EntityTagsChanged,
    /// Discovery reported it again and its data was merged in.
    EntityRediscovered,
    /// Host `host_id` was merged into this one: the surviving host, or a row that moved over
    /// from it.
    EntityMergedFrom { host_id: Uuid },
    /// The hypervisor or runtime it points at was merged into another, so it points at the
    /// survivor.
    EntityVirtualizerRepointed,
    /// A daemon and its API key were bound to each other during provisioning.
    EntityKeyBound,
    /// The API key passed its expiry and was disabled.
    EntityKeyExpired,
    /// The API key authenticated a request, moving its last-used time.
    EntityKeyUsed,
    /// It belonged to another device sharing a host, and moved off `from_host_id`.
    EntityAddressesDetached { from_host_id: Uuid },
    /// Server-side bookkeeping no one asked for: a foreign key refreshed, a cached value
    /// recomputed.
    EntityMaintained,
    /// The daemon checked in.
    DaemonHeartbeat,
    /// The daemon reported its status, version or capabilities.
    DaemonStatusReported,
    /// The daemon started and reported its version.
    DaemonStarted,
    /// The daemon's installer reported a stage, or the server refused its first connection.
    DaemonInstallReported,
    /// A licensed server's installer reported a stage.
    ServerInstallReported,
    /// The daemon registered again with the same identity.
    DaemonReregistered,
    /// The server could not poll the daemon and stopped. `rejected_by_daemon` when the daemon
    /// answered with a client error (a key mismatch), not a network failure.
    DaemonPollFailed {
        error: String,
        rejected_by_daemon: bool,
    },
    /// A person asked the server to try an unreachable daemon again.
    DaemonRetryRequested,
    /// The server gave up on the daemon and then reached it again on its own.
    DaemonReachedAgain,
    /// The daemon now serves HTTPS, so the server moved its address from `http://`.
    DaemonMovedToHttps,
    /// The daemon went quiet and was put on standby, or came back from it.
    DaemonStandbyChanged,
    /// Discovery matched this host to an existing one, by `matched_by`.
    HostRediscovered { matched_by: HostMatchedBy },
    /// Container details that named the service as its own owner were dropped.
    ServiceContainerDetailsRejected,
    /// It took the container details of the generic container service discovery found on its
    /// port.
    ServiceContainerAdopted,
    /// Discovery identified the same software as another type.
    ServiceReidentified,
    /// A neighbour advertised its OS over LLDP.
    HostOsAdvertisedOverLldp,
    /// A MAC address tied it to its IP address.
    InterfaceLinkedByMac,
    /// Interface `interface_id`, a second row for the same port, was merged into it.
    InterfaceMergedFrom { interface_id: Uuid },
    /// Its interface moved to a new address in the same range.
    IpAddressRehomed,
    /// Its subnet was merged into a range that contains it.
    IpAddressSubnetMerged,
    /// Its subnet was narrowed and no longer held it, so it moved to one that does.
    IpAddressSubnetNarrowed,
    /// A subnet was moved over it that holds it more specifically than the one it was in.
    IpAddressSubnetWidened,
    /// A member service changed or went, so the members were updated.
    DependencyMembersChanged,
    /// Discovery read the range again: last seen refreshed, type corrected, or an owner adopted.
    SubnetRediscovered,
    /// Scheduling it failed, so it was disabled.
    DiscoveryScheduleFailed { error: String },
    /// Billing changed: Stripe reported a subscription, invoice or payment change.
    OrganizationBillingSynced,
    /// Its licence key was issued, rotated, or switched type.
    OrganizationLicenseKeyChanged,
    /// It finished or dismissed a Setup item.
    #[serde(alias = "OrganizationOnboardingMilestone")]
    OrganizationSetupRecorded,
    /// Demo data was seeded into it.
    OrganizationDemoPopulated,
    /// Its owner reset it: everything but the organization and its owner was deleted, and it
    /// gets back the setup data it started with. `had_sites` says whether it had a site before.
    OrganizationReset { had_sites: bool },
    /// A notification was sent, and recorded so it isn't sent again.
    OrganizationNotificationRecorded,
    /// It turned off one email category from an unsubscribe link. `category` is the category's
    /// id, e.g. `discovery_digest`.
    UserUnsubscribed { category: String },
    /// SES reported a spam complaint from its address, so every pausable email was turned off.
    UserEmailComplaintReceived,
    /// It was given a token for one-click unsubscribe links.
    UserUnsubscribeTokenIssued,
    /// It linked an OIDC account.
    UserOidcLinked,
    /// It unlinked an OIDC account.
    UserOidcUnlinked,
    /// Its password was changed.
    UserPasswordChanged,
    /// A password reset was requested for it.
    UserPasswordResetRequested,
    /// Its password reset token expired and was cleared.
    UserPasswordResetExpired,
    /// Its password was reset with a reset token.
    UserPasswordReset,
    /// A verification email was requested for it.
    UserVerificationRequested,
    /// It confirmed a new email address.
    UserEmailChanged,
    /// It verified its email address.
    UserEmailVerified,
    /// It joined an organization by invite.
    UserJoinedOrganization,
    /// It has seen the release notes up to a version.
    UserReleaseNotesSeen,
    /// It accepted the terms.
    UserTermsAccepted,
    /// It was emailed notice of a terms update.
    UserTermsNotified,
    /// The relay deferred its terms notice, so the next dispatch pass sends it.
    UserTermsNoticeDeferred,
    /// The API key was rotated.
    EntityKeyRotated,
}

/// How discovery matched a reported host to an existing one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(tag = "type")]
pub enum HostMatchedBy {
    Mac,
    IpAddress {
        ip: IpAddr,
    },
    VirtualRouterIp {
        ip: IpAddr,
    },
    ChassisId {
        chassis_id: String,
    },
    /// The daemon reported the host's id.
    DaemonReportedId,
    /// A container host, matched by its container under the same runtime: the same container,
    /// or the one its runtime recreated in its place.
    ContainerIdentity,
}

/// What an update does with a service's type, by the update's reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceTypeWrite {
    /// The type is what a person asked for.
    PersonsChoice,
    /// The caller settled the type itself.
    AsGiven,
    /// The caller carries a copy of the row it read earlier, which can predate a person's choice.
    KeepStored,
}

impl UpdateReason {
    /// Every reason is named, so a new one for a person's edit can't silently drop the type.
    pub fn service_type_write(&self) -> ServiceTypeWrite {
        match self {
            Self::EntityRequested => ServiceTypeWrite::PersonsChoice,
            Self::EntityMergedFrom { .. } => ServiceTypeWrite::AsGiven,
            Self::EntityTagsChanged
            | Self::EntityRediscovered
            | Self::EntityVirtualizerRepointed
            | Self::EntityKeyBound
            | Self::EntityKeyExpired
            | Self::EntityKeyUsed
            | Self::EntityAddressesDetached { .. }
            | Self::EntityMaintained
            | Self::DaemonHeartbeat
            | Self::DaemonStatusReported
            | Self::DaemonStarted
            | Self::DaemonInstallReported
            | Self::ServerInstallReported
            | Self::DaemonReregistered
            | Self::DaemonPollFailed { .. }
            | Self::DaemonRetryRequested
            | Self::DaemonReachedAgain
            | Self::DaemonMovedToHttps
            | Self::DaemonStandbyChanged
            | Self::HostRediscovered { .. }
            | Self::ServiceContainerDetailsRejected
            | Self::ServiceContainerAdopted
            | Self::ServiceReidentified
            | Self::HostOsAdvertisedOverLldp
            | Self::InterfaceLinkedByMac
            | Self::InterfaceMergedFrom { .. }
            | Self::IpAddressRehomed
            | Self::IpAddressSubnetMerged
            | Self::IpAddressSubnetNarrowed
            | Self::IpAddressSubnetWidened
            | Self::DependencyMembersChanged
            | Self::SubnetRediscovered
            | Self::DiscoveryScheduleFailed { .. }
            | Self::OrganizationBillingSynced
            | Self::OrganizationLicenseKeyChanged
            | Self::OrganizationSetupRecorded
            | Self::OrganizationDemoPopulated
            | Self::OrganizationReset { .. }
            | Self::OrganizationNotificationRecorded
            | Self::UserUnsubscribed { .. }
            | Self::UserEmailComplaintReceived
            | Self::UserUnsubscribeTokenIssued
            | Self::UserOidcLinked
            | Self::UserOidcUnlinked
            | Self::UserPasswordChanged
            | Self::UserPasswordResetRequested
            | Self::UserPasswordResetExpired
            | Self::UserPasswordReset
            | Self::UserVerificationRequested
            | Self::UserEmailChanged
            | Self::UserEmailVerified
            | Self::UserJoinedOrganization
            | Self::UserReleaseNotesSeen
            | Self::UserTermsAccepted
            | Self::UserTermsNotified
            | Self::UserTermsNoticeDeferred
            | Self::EntityKeyRotated => ServiceTypeWrite::KeepStored,
        }
    }

    /// The reason as the end of a sentence about the updated entity: "updated: <this>".
    pub fn describe(&self) -> String {
        match self {
            Self::EntityRequested => "requested".to_string(),
            Self::EntityTagsChanged => "its tags changed".to_string(),
            Self::EntityRediscovered => "discovery reported it again".to_string(),
            Self::EntityMergedFrom { host_id } => format!("host {host_id} was merged in"),
            Self::EntityVirtualizerRepointed => {
                "its hypervisor or runtime was merged into another".to_string()
            }
            Self::EntityKeyBound => "a daemon and its API key were bound".to_string(),
            Self::EntityKeyExpired => "the key expired and was disabled".to_string(),
            Self::EntityKeyUsed => "the key was used".to_string(),
            Self::EntityAddressesDetached { from_host_id } => {
                format!("moved off host {from_host_id}, which another device shares")
            }
            Self::EntityMaintained => "server bookkeeping".to_string(),
            Self::DaemonHeartbeat => "the daemon checked in".to_string(),
            Self::DaemonStatusReported => "the daemon reported its status".to_string(),
            Self::DaemonStarted => "the daemon started".to_string(),
            Self::DaemonInstallReported => "the daemon's install reported its progress".to_string(),
            Self::ServerInstallReported => "the server's install reported its progress".to_string(),
            Self::DaemonReregistered => "the daemon registered again".to_string(),
            Self::DaemonPollFailed {
                error,
                rejected_by_daemon: true,
            } => format!(
                "the daemon rejected the poll ({error}), likely an API key mismatch. \
                 Re-provision or reinstall the daemon so its key matches the server"
            ),
            Self::DaemonPollFailed { error, .. } => format!("polling failed: {error}"),
            Self::DaemonRetryRequested => "a retry was requested".to_string(),
            Self::DaemonReachedAgain => "the server reached it again".to_string(),
            Self::DaemonMovedToHttps => "it now serves HTTPS".to_string(),
            Self::DaemonStandbyChanged => "its standby state changed".to_string(),
            Self::HostRediscovered { matched_by } => match matched_by {
                HostMatchedBy::Mac => "rediscovered, matched by MAC address".to_string(),
                HostMatchedBy::IpAddress { ip } => format!("rediscovered, matched by address {ip}"),
                HostMatchedBy::VirtualRouterIp { ip } => {
                    format!("rediscovered, matched by virtual router address {ip}")
                }
                HostMatchedBy::ChassisId { chassis_id } => {
                    format!("rediscovered, matched by chassis id {chassis_id}")
                }
                HostMatchedBy::DaemonReportedId => {
                    "rediscovered, matched by the id the daemon reported".to_string()
                }
                HostMatchedBy::ContainerIdentity => {
                    "rediscovered, matched by its container under the same runtime".to_string()
                }
            },
            Self::ServiceContainerDetailsRejected => {
                "container details naming it as its own owner were dropped".to_string()
            }
            Self::ServiceContainerAdopted => {
                "it took the details of the generic container on its port".to_string()
            }
            Self::ServiceReidentified => "discovery identified it as another type".to_string(),
            Self::HostOsAdvertisedOverLldp => "a neighbour advertised its OS".to_string(),
            Self::InterfaceLinkedByMac => "linked to its address by MAC".to_string(),
            Self::InterfaceMergedFrom { interface_id } => {
                format!("interface {interface_id}, a second row for the same port, was merged in")
            }
            Self::IpAddressRehomed => "its interface changed address".to_string(),
            Self::IpAddressSubnetMerged => "its subnet was merged into another".to_string(),
            Self::IpAddressSubnetNarrowed => {
                "its subnet was narrowed and no longer held it".to_string()
            }
            Self::IpAddressSubnetWidened => {
                "a subnet that holds it more specifically was moved over it".to_string()
            }
            Self::DependencyMembersChanged => "a member service changed".to_string(),
            Self::SubnetRediscovered => "discovery read the range again".to_string(),
            Self::DiscoveryScheduleFailed { error } => {
                format!("scheduling failed, so it was disabled: {error}")
            }
            Self::OrganizationBillingSynced => "billing changed".to_string(),
            Self::OrganizationLicenseKeyChanged => "its licence key changed".to_string(),
            Self::OrganizationSetupRecorded => "it finished or dismissed a setup item".to_string(),
            Self::OrganizationDemoPopulated => "demo data was seeded".to_string(),
            Self::OrganizationReset { .. } => "its data was reset".to_string(),
            Self::OrganizationNotificationRecorded => "a notification was recorded".to_string(),
            Self::UserUnsubscribed { category } => {
                format!("it unsubscribed from {category} emails")
            }
            Self::UserEmailComplaintReceived => {
                "SES reported a complaint, so its pausable emails were turned off".to_string()
            }
            Self::UserUnsubscribeTokenIssued => "an unsubscribe token was issued".to_string(),
            Self::UserOidcLinked => "an OIDC account was linked".to_string(),
            Self::UserOidcUnlinked => "an OIDC account was unlinked".to_string(),
            Self::UserPasswordChanged => "its password was changed".to_string(),
            Self::UserPasswordResetRequested => "a password reset was requested".to_string(),
            Self::UserPasswordResetExpired => "its reset token expired".to_string(),
            Self::UserPasswordReset => "its password was reset".to_string(),
            Self::UserVerificationRequested => "a verification email was requested".to_string(),
            Self::UserEmailChanged => "it confirmed a new email address".to_string(),
            Self::UserEmailVerified => "it verified its email address".to_string(),
            Self::UserJoinedOrganization => "it joined an organization by invite".to_string(),
            Self::UserReleaseNotesSeen => "it saw the release notes".to_string(),
            Self::UserTermsAccepted => "it accepted the terms".to_string(),
            Self::UserTermsNotified => "it was emailed a terms notice".to_string(),
            Self::UserTermsNoticeDeferred => "the relay deferred its terms notice".to_string(),
            Self::EntityKeyRotated => "the key was rotated".to_string(),
        }
    }
}

fn join(addresses: &[IpAddr]) -> String {
    addresses
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Who moved a trial's end date.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    strum::Display,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum TrialExtensionSource {
    /// The org's own one-time extension from Billing settings.
    User,
    /// Scanopy staff, by moving the trial end in the Stripe dashboard.
    Staff,
    /// A mid-trial plan change to a plan with a longer trial. Leaves the
    /// self-serve extension available.
    PlanSwitch,
}

#[derive(
    strum::IntoStaticStr,
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Serialize,
    Deserialize,
    PartialEq,
    strum::Display,
    EnumDiscriminants,
)]
#[serde(tag = "type")]
#[strum(serialize_all = "snake_case")]
#[strum_discriminants(derive(
    Hash,
    EnumIter,
    strum::Display,
    strum::AsRefStr,
    Serialize,
    Deserialize,
))]
pub enum BillingOperation {
    CheckoutStarted {
        plan: BillingPlan,
        has_trial: bool,
        /// Started by Scanopy on the default trial plan rather than picked in the plan picker,
        /// so analytics can tell a signup's trial from a plan choice.
        #[serde(default)]
        auto_started: bool,
        /// The checkout session, or the subscription when checkout was skipped. Log only.
        #[serde(skip)]
        stripe_id: String,
        /// The subscription's status when checkout was skipped; `None` for a checkout session,
        /// which has no subscription yet. Log only.
        #[serde(skip)]
        subscription_status: Option<SubscriptionStatus>,
    },
    CheckoutCompleted {
        plan: BillingPlan,
        included_sites: Option<u64>,
        included_seats: Option<u64>,
        mrr_amount_cents: i64,
        is_trialing: bool,
        /// Stripe `sub.items.data[0].current_period_end` at checkout — None
        /// for Free direct-activation (no Stripe sub).
        next_renewal_at: Option<DateTime<Utc>>,
    },
    TrialStarted {
        plan: BillingPlan,
        trial_end: DateTime<Utc>,
        trial_days: u32,
    },
    TrialWillEnd {
        plan: BillingPlan,
        has_payment_method: bool,
        /// Stripe's `trial_start`. The org row keeps only the end, and a
        /// staff extension moves that by an amount the row doesn't record.
        trial_started_at: Option<DateTime<Utc>>,
        /// The org has not used its one self-serve trial extension.
        #[serde(default)]
        can_extend: bool,
        /// A quote is out that the org hasn't accepted. It doesn't pay for anything until it is
        /// accepted, so the trial still ends without payment, and accepting it is the way to pay.
        #[serde(default)]
        quote_pending: bool,
    },
    /// A trial converted to a paid subscription. A trial that ends without
    /// converting cancels the subscription, so it arrives as
    /// `SubscriptionCancelled { was_trialing: true }` instead.
    TrialEnded {
        plan: BillingPlan,
        /// New `sub.items.data[0].current_period_end` after the trial→paid
        /// snap.
        next_renewal_at: Option<DateTime<Utc>>,
    },
    PlanChanged {
        from: BillingPlan,
        to: BillingPlan,
        is_downgrade: bool,
        /// `sub.items.data[0].current_period_end` after the change.
        next_renewal_at: Option<DateTime<Utc>>,
        /// The license key type the org holds, captured at the publish site.
        /// A change between self-hosted plans reaches an online key on its
        /// own, and an air-gapped key has to be copied again, so the email
        /// differs. `None` for an org that never issued a key, and on events
        /// recorded before this field existed.
        license_key_type: Option<LicenseKeyType>,
    },
    SubscriptionCancelled {
        plan: BillingPlan,
        reason_code: Option<CancelReason>,
        stripe_feedback: Option<CancellationDetailsFeedback>,
        stripe_reason: Option<CancellationDetailsReason>,
        /// Typed by staff.
        internal_reason: Redacted<Option<String>>,
        /// Typed by the customer.
        comment: Redacted<Option<String>>,
        period_end: DateTime<Utc>,
        was_trialing: bool,
        mrr_amount_cents: i64,
        tenure_days: u32,
        /// The license key type the org holds, captured at the publish site.
        /// An online key dies at the server's next check-in and an air-gapped
        /// key runs to its embedded expiry, so the email differs. `None` for
        /// an org that never issued a key, and on events recorded before this
        /// field existed.
        license_key_type: Option<LicenseKeyType>,
        /// The subscription ended for non-payment and we wrote off the unpaid
        /// invoice, so the licence stopped with it rather than running to the
        /// end of a period the customer paid for.
        ///
        /// Carried rather than derived because the write-off's claw-back
        /// reaches the org row through a Stripe round trip, arriving after
        /// this event. A subscriber that read `license_paid_through` would see
        /// the date as it stood before the write-off and promise the customer
        /// time we had just taken away. False on rows written before the
        /// write-off existed, all of which were ordinary endings.
        #[serde(default)]
        defaulted: bool,
    },
    PaymentSucceeded {
        invoice: BillingInvoice,
        /// The org's `license_paid_through` as it stood before this payment
        /// advanced it, captured at the publish site.
        ///
        /// The air-gapped renewal email needs it to name the expiry baked
        /// into the key already installed on the customer's server. Reading
        /// the org row instead reads the value after this payment, which
        /// is applied to that column before this event is published, so the
        /// old date is gone. `None` when the org had no paid-through.
        previous_license_paid_through: Option<DateTime<Utc>>,
    },
    /// Stripe finalized an invoice sent to the customer for payment by its due
    /// date (`invoice.finalized`, `send_invoice` only). Applying it
    /// licenses the self-hosted servers until the due date plus grace, so a
    /// buyer paying by invoice can deploy before the money arrives.
    InvoiceIssued {
        invoice: BillingInvoice,
    },
    /// A sent invoice will never be paid: voided, or marked uncollectible.
    /// Applying it takes back the license period it granted.
    InvoiceVoided {
        invoice: BillingInvoice,
    },
    /// An organization that lapsed for non-payment settled the invoice we had
    /// written off, and is back on its plan with a replacement subscription.
    ///
    /// Carries the resumed date rather than leaving it to `PaymentSucceeded`,
    /// which fires first on the same organization and restores the invoice's
    /// own term end. That is the wrong date for anyone settling late: the
    /// service they are owed starts when they pay, not when the invoice said.
    LicenseResumed {
        plan: BillingPlan,
        resumed_through: DateTime<Utc>,
        next_renewal_at: Option<DateTime<Utc>>,
        /// The replacement subscription. Log only.
        #[serde(skip)]
        subscription_id: String,
        /// The written-off invoice the customer settled. Log only.
        #[serde(skip)]
        invoice_id: String,
    },
    /// Stripe could not finalize a draft licence invoice
    /// (`invoice.finalization_failed`), so it was never issued or emailed and
    /// no licence period was granted. Carries Stripe's reason, usually a
    /// rejected tax ID, for the email that asks the owner to check the
    /// billing details. Implies no status: the org keeps whatever it had.
    InvoiceFinalizationFailed {
        invoice: BillingInvoice,
        /// Stripe's message, which can quote the customer's billing details.
        reason: Redacted<String>,
    },
    /// A sent invoice passed its due date unpaid (`invoice.overdue`). Stripe
    /// makes no charge attempt on one, so `PaymentFailed` never fires and this
    /// is the only signal that an invoice buyer has stopped paying. The
    /// license keeps its grace period; the status is what changes.
    InvoiceOverdue {
        invoice: BillingInvoice,
    },
    PaymentFailed {
        #[telemetry(reason = "a Stripe invoice id")]
        invoice_id: Disclosed<String>,
        amount_cents: i64,
        plan: BillingPlan,
        attempt_count: u32,
    },
    PaymentActionRequired {
        #[telemetry(reason = "a Stripe invoice id")]
        invoice_id: Disclosed<String>,
        /// Stripe-hosted authorization URL (3DS/SCA). Set in the cloud
        /// invoice payload; the email CTA links here directly so the user
        /// completes authorization on Stripe's page instead of navigating
        /// our settings modal.
        /// Sent as `has_hosted_invoice_url`: the URL opens the invoice without signing in.
        hosted_invoice_url: Withheld<Option<String>>,
    },
    PaymentRecovered {
        #[telemetry(reason = "a Stripe invoice id")]
        invoice_id: Disclosed<String>,
        amount_cents: i64,
        plan: BillingPlan,
        attempt_count: u32,
        /// `sub.items.data[0].current_period_end` after the recovery.
        next_renewal_at: Option<DateTime<Utc>>,
    },
    FeatureLimitHit {
        limit_type: LimitType,
        current_count: u64,
        limit: u64,
        plan: BillingPlan,
        source: LimitSource,
    },
    Paused {
        plan: BillingPlan,
        duration_days: u32,
        resumes_at: DateTime<Utc>,
        /// Log only.
        #[serde(skip)]
        subscription_id: String,
    },
    Resumed {
        was_early: bool,
        /// Log only.
        #[serde(skip)]
        subscription_id: String,
        /// The prorated credit posted to the customer's balance; `None` when none was due. Log
        /// only.
        #[serde(skip)]
        pause_credit_cents: Option<i64>,
    },
    /// The trial end moved later while the subscription was trialing, by the
    /// self-serve extend or by Scanopy staff in the Stripe dashboard.
    TrialExtended {
        plan: BillingPlan,
        days_added: u32,
        new_trial_end: DateTime<Utc>,
        source: TrialExtensionSource,
        /// Whether the subscription can be paid at the new trial end: a card
        /// on file or invoice billing. Decided as for `TrialWillEnd`.
        has_payment_method: bool,
        /// A cancellation is scheduled, so the trial ends without a charge
        /// even with a payment method on file.
        cancellation_scheduled: bool,
    },
    CancellationInitiated {
        /// The plan being cancelled. Subscribers segment on it: a self-hosted
        /// plan's cancellation is about a license key, not cloud access.
        /// `None` on events recorded before this field existed.
        plan: Option<BillingPlan>,
        reason_code: Option<CancelReason>,
        stripe_feedback: Option<CancellationDetailsFeedback>,
        stripe_reason: Option<CancellationDetailsReason>,
        /// Typed by the customer.
        comment: Redacted<Option<String>>,
        save_offer_shown: Vec<SaveOffer>,
        save_offer_redeemed: Option<SaveOffer>,
        planned_period_end: DateTime<Utc>,
        /// Log only.
        #[serde(skip)]
        subscription_id: String,
    },
    /// User-provided cancellation reason/comment, captured on a follow-up
    /// Stripe webhook (Portal-with-reason flow) ~hundreds of ms after the
    /// initial `CancellationInitiated`. Separate event because Stripe persists
    /// the two pieces of state at different times and either may fire alone
    /// — no-reason Portal cancels never produce this event.
    CancellationFeedbackProvided {
        stripe_feedback: Option<CancellationDetailsFeedback>,
        stripe_reason: Option<CancellationDetailsReason>,
        /// Typed by the customer.
        comment: Redacted<Option<String>>,
    },
    /// User cleared a pending cancellation (via in-app reactivate). Stripe's
    /// `cancel_at` flips from `Some(period_end)` back to `None`; we emit this
    /// so the `implied_status` mirror restores `plan_status`
    /// and analytics subscribers can attribute the un-churn. `trialing` carries
    /// the live Stripe subscription status so a sub reactivated mid-trial
    /// returns to `trialing` rather than being mislabelled `active`.
    Reactivated {
        trialing: bool,
        /// `sub.items.data[0].current_period_end` after the cancel was cleared.
        next_renewal_at: Option<DateTime<Utc>>,
        /// Log only.
        #[serde(skip)]
        subscription_id: String,
    },
    /// Save-offer discount applied — applying it persists the
    /// percent + expiry so the eligibility gate (once per org) can read
    /// them, the BillingTab chip can render the live percent, and the
    /// cancel modal can drop the Discount panel on a subsequent visit.
    DiscountApplied {
        percent_off: i64,
        expires_at: DateTime<Utc>,
        /// Log only.
        #[serde(skip)]
        subscription_id: String,
        /// Every discount on the subscription after the apply. Log only.
        #[serde(skip)]
        discount_ids: Vec<String>,
    },
    PaymentMethodAdded,
    PaymentMethodRemoved,
    /// Stripe customer was created for this org; the subscriber records the
    /// customer id so downstream operations can address it. Fires from
    /// `get_or_create_customer` the first time we mint a customer for the
    /// org. Telemetry-only with respect to plan_status.
    StripeCustomerCreated {
        #[telemetry(reason = "a Stripe customer id")]
        customer_id: Disclosed<String>,
        /// An existing customer whose metadata named the org, rather than a new one. Log only.
        #[serde(skip)]
        adopted: bool,
    },
    /// A self-hosted org's plan was reconciled to the tier its license entitles,
    /// in either direction. Emitted at startup and each time an online key's
    /// entitlement is swapped in, never by Stripe. Applying it
    /// writes the new plan; email is deliberately not sent (the email subscriber
    /// allowlists discriminants and excludes this one) so a silent instance-level
    /// upgrade doesn't spam org owners. Transient/event-only — never persisted to
    /// a `BillingOperation` DB column, so it is intentionally absent from the
    /// `DbEnumContributor` baseline (matches `StripeCustomerCreated` etc.).
    LicenseReconciled {
        from: BillingPlan,
        to: BillingPlan,
    },
}

impl BillingOperation {
    /// The Stripe ids and amounts a variant carries only for the log, as a readable line. They
    /// are `#[serde(skip)]`, so neither the JSON line nor PostHog sees them; this is where they
    /// reach the log. `None` for a variant without any.
    pub fn describe_log_only_fields(&self) -> Option<String> {
        match self {
            Self::CheckoutStarted {
                stripe_id,
                subscription_status,
                ..
            } => Some(match subscription_status {
                Some(status) => format!("subscription {stripe_id} ({status})"),
                None => format!("checkout session {stripe_id}"),
            }),
            Self::LicenseResumed {
                subscription_id,
                invoice_id,
                ..
            } => Some(format!(
                "settled invoice {invoice_id}, subscription {subscription_id}"
            )),
            Self::Resumed {
                subscription_id,
                pause_credit_cents,
                ..
            } => Some(match pause_credit_cents {
                Some(cents) => {
                    format!("subscription {subscription_id}, pause credit {cents} cents")
                }
                None => format!("subscription {subscription_id}, no pause credit due"),
            }),
            Self::DiscountApplied {
                subscription_id,
                discount_ids,
                ..
            } => Some(format!(
                "subscription {subscription_id}, discounts {}",
                discount_ids.join(", ")
            )),
            Self::StripeCustomerCreated {
                customer_id,
                adopted,
            } => Some(if *adopted {
                format!("adopted existing customer {customer_id}")
            } else {
                format!("created customer {customer_id}")
            }),
            Self::Paused {
                subscription_id, ..
            }
            | Self::CancellationInitiated {
                subscription_id, ..
            }
            | Self::Reactivated {
                subscription_id, ..
            } => Some(format!("subscription {subscription_id}")),
            _ => None,
        }
    }

    /// Plan carried by the event, where the variant has one. Used by analytics
    /// subscribers (PostHog person properties) that need the
    /// plan name without a per-call-site exhaustive match.
    pub fn plan(&self) -> Option<&BillingPlan> {
        match self {
            Self::CheckoutStarted { plan, .. }
            | Self::CheckoutCompleted { plan, .. }
            | Self::TrialStarted { plan, .. }
            | Self::TrialWillEnd { plan, .. }
            | Self::TrialExtended { plan, .. }
            | Self::TrialEnded { plan, .. }
            | Self::SubscriptionCancelled { plan, .. }
            | Self::FeatureLimitHit { plan, .. }
            | Self::Paused { plan, .. }
            | Self::PaymentFailed { plan, .. }
            | Self::PaymentRecovered { plan, .. } => Some(plan),
            Self::PlanChanged { to, .. } | Self::LicenseReconciled { to, .. } => Some(to),
            Self::CancellationInitiated { plan, .. } => plan.as_ref(),
            _ => None,
        }
    }

    /// A receipt or "your plan is active" notice for a customer paying
    /// nothing: a cloud renewal invoice that charged nothing, or a
    /// non-trial cloud checkout or trial conversion onto a plan priced at
    /// zero. The email and PostHog subscribers skip these; every other
    /// subscriber still sees them.
    pub fn is_zero_dollar_notice(&self) -> bool {
        match self {
            Self::PaymentSucceeded { invoice, .. } => {
                invoice.is_cloud_renewal() && invoice.charged_nothing()
            }
            Self::CheckoutCompleted {
                plan, is_trialing, ..
            } => plan.license_plan().is_none() && !is_trialing && plan.is_priced_at_zero(),
            Self::TrialEnded { plan, .. } => plan.is_priced_at_zero(),
            _ => false,
        }
    }

    /// Id of the plan the org *lands on* after this event, for the PostHog
    /// person/group `plan_type`: the same string as the event's
    /// `metadata.plan.type` and the frontend's `plan_type`. A
    /// `SubscriptionCancelled` leaves the org on the plan it carries (lapsed,
    /// read-only), so this is `plan()` for every variant; it stays a separate
    /// accessor so the analytics call site names the intent.
    pub fn resulting_plan_id(&self) -> Option<&'static str> {
        use crate::server::shared::types::metadata::HasId;
        self.plan().map(|p| p.id())
    }

    /// Canonical mapping from a billing event to the `PlanStatus` it implies
    /// — or `None` for telemetry-only variants that don't affect status.
    /// Single source of truth used by the organization `plan_status` write
    /// and PostHog person properties.
    pub fn implied_status(&self) -> Option<crate::server::billing::types::base::PlanStatus> {
        use crate::server::billing::types::base::PlanStatus;
        match self {
            Self::CheckoutCompleted { .. }
            | Self::PaymentRecovered { .. }
            | Self::Resumed { .. }
            | Self::LicenseResumed { .. }
            | Self::Reactivated {
                trialing: false, ..
            } => Some(PlanStatus::Active),

            // A full cancellation (trialing or not) leaves the org on the
            // plan it carries, lapsed: read-only until it chooses a paid plan.
            // The matching arm of `BillingOperation::apply` clears the subscription
            // mirrors (renewal date, invoice billing, discount) off the same
            // event; the status is what makes it read-only.
            Self::SubscriptionCancelled { .. } => Some(PlanStatus::Cancelled),

            Self::Reactivated { trialing: true, .. } | Self::TrialStarted { .. } => {
                Some(PlanStatus::Trialing)
            }
            Self::TrialEnded { .. } => Some(PlanStatus::Active),

            Self::PaymentFailed { .. }
            | Self::PaymentActionRequired { .. }
            | Self::InvoiceOverdue { .. } => Some(PlanStatus::PastDue),

            Self::Paused { .. } => Some(PlanStatus::Paused),

            Self::CancellationInitiated { .. } => Some(PlanStatus::PendingCancellation),

            // Telemetry-only — no state implication.
            //
            // - `PlanChanged` describes a plan transition, not a status
            //   transition. At its only emission site (tier switch on an
            //   active sub) `plan_status` was `Active` and stays `Active`;
            //   the lifecycle event that triggered the switch (or didn't
            //   trigger one — for paid→paid tier switches there's no
            //   accompanying status change) owns the status.
            // - `PaymentSucceeded` fires on every invoice.paid webhook
            //   including the $0 trial-setup invoice Stripe creates
            //   alongside `customer.subscription.created`. Treating it as
            //   `Active` would race the `TrialStarted` write and clobber
            //   `plan_status='trialing'`. Subscription lifecycle is owned by
            //   `CheckoutCompleted` / `TrialStarted` / `TrialEnded` /
            //   `Paused` / `Resumed` / `Cancelled`, and dunning recovery by
            //   `PaymentRecovered` — which fires inside `handle_invoice_paid`
            //   BEFORE `PaymentSucceeded` for the was-past-due case, so we
            //   lose nothing.
            // `LicenseReconciled` swaps the org's plan (Community →
            // CommercialSelfHosted) but implies no status transition — both are
            // billing-exempt self-hosted plans. Like `PlanChanged`, the plan
            // write is its arm in `BillingOperation::apply`, not `plan_status`.
            // The license key and check-in variants describe a customer
            // server, not the subscription.
            // - `TrialExtended` fires only on a trial, which is `Trialing` or,
            //   with a cancellation scheduled, `PendingCancellation`. Implying
            //   `Trialing` would clear the scheduled cancellation, and the next
            //   update would announce it a second time.
            Self::CheckoutStarted { .. }
            | Self::TrialExtended { .. }
            | Self::PlanChanged { .. }
            | Self::LicenseReconciled { .. }
            | Self::TrialWillEnd { .. }
            | Self::FeatureLimitHit { .. }
            | Self::PaymentSucceeded { .. }
            | Self::InvoiceIssued { .. }
            | Self::InvoiceVoided { .. }
            | Self::InvoiceFinalizationFailed { .. }
            | Self::DiscountApplied { .. }
            | Self::CancellationFeedbackProvided { .. }
            | Self::StripeCustomerCreated { .. }
            | Self::PaymentMethodAdded
            | Self::PaymentMethodRemoved => None,
        }
    }
}

#[derive(
    strum::IntoStaticStr,
    crate::server::shared::telemetry::TelemetrySafe,
    Debug,
    Clone,
    Serialize,
    Deserialize,
    PartialEq,
    strum::Display,
    EnumDiscriminants,
)]
#[serde(tag = "type")]
#[strum(serialize_all = "snake_case")]
#[strum_discriminants(derive(
    Hash,
    EnumIter,
    strum::Display,
    strum::AsRefStr,
    Serialize,
    Deserialize,
))]
pub enum AnalyticsOperation {
    TopologyShareViewed {
        share_id: Uuid,
        has_password: bool,
    },
    TopologyEmbedViewed {
        share_id: Uuid,
        has_password: bool,
    },
    /// An email left for a user with an account. `utm_campaign` and
    /// `utm_medium` are the values the email's links carry, so a send joins
    /// the landing pageview a click produces.
    EmailSent {
        #[telemetry(reason = "a campaign name from `EmailType::campaign`, set in code")]
        utm_campaign: Disclosed<String>,
        #[telemetry(reason = "a medium name set in code")]
        utm_medium: Disclosed<String>,
        user_id: Uuid,
    },
    /// An inactive organization's users were emailed that it is deleted on `deletion_at` unless
    /// one of them signs in. `recipients` is how many of the emails went out.
    InactiveOrganizationNoticeSent {
        notice: InactivityNotice,
        deletion_at: DateTime<Utc>,
        recipients: usize,
    },
    /// A deletion the inactive organization had been warned of was called off.
    InactiveOrganizationDeletionCancelled {
        reason: InactivityDeletionCancelReason,
    },
    /// A user had an install command emailed to themselves. The email carries every step.
    /// Published as that user.
    InstallCommandEmailed {
        plan: BillingPlan,
        target: InstallCommandTarget,
    },
    /// An install reported a stage: `failure` is set when the stage failed. Published as the
    /// daemon, or the server, that reported it.
    InstallReported {
        target: crate::installer::report::InstallTarget,
        stage: crate::installer::report::InstallStage,
        failure: Option<crate::installer::report::InstallFailure>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::billing::plans::get_free_plan;

    fn round_trip(op: BillingOperation) {
        let json = serde_json::to_string(&op).expect("serialize");
        let back: BillingOperation = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(op, back, "round-trip mismatch for {json}");
    }

    #[test]
    fn license_reconciled_round_trip() {
        use crate::server::billing::plans::{get_commercial_self_hosted_plan, get_community_plan};
        round_trip(BillingOperation::LicenseReconciled {
            from: get_community_plan(),
            to: get_commercial_self_hosted_plan(),
        });
    }

    #[test]
    fn license_reconciled_plan_reports_target() {
        use crate::server::billing::plans::{get_commercial_self_hosted_plan, get_community_plan};
        use crate::server::shared::types::metadata::HasId;
        let op = BillingOperation::LicenseReconciled {
            from: get_community_plan(),
            to: get_commercial_self_hosted_plan(),
        };
        // PostHog labels `plan_type` off `resulting_plan_id()` → must be the
        // upgraded target, not null, so analytics don't clobber the plan.
        assert_eq!(op.plan(), Some(&get_commercial_self_hosted_plan()));
        assert_eq!(
            op.resulting_plan_id(),
            Some(get_commercial_self_hosted_plan().id())
        );
        // Plan swap, not a status transition.
        assert_eq!(op.implied_status(), None);
    }

    #[test]
    fn subscription_cancelled_round_trip_with_all_optionals_some() {
        round_trip(BillingOperation::SubscriptionCancelled {
            plan: get_free_plan(),
            reason_code: Some(crate::server::billing::types::base::CancelReason::TooExpensive),
            stripe_feedback: Some(CancellationDetailsFeedback::TooExpensive),
            stripe_reason: Some(CancellationDetailsReason::PaymentFailed),
            internal_reason: Some("admin".to_string()).into(),
            comment: Some("not for me".to_string()).into(),
            period_end: DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap(),
            was_trialing: true,
            mrr_amount_cents: 9900,
            tenure_days: 42,
            license_key_type: Some(LicenseKeyType::Offline),
            defaulted: false,
        });
    }

    #[test]
    fn subscription_cancelled_round_trip_with_all_optionals_none() {
        round_trip(BillingOperation::SubscriptionCancelled {
            plan: get_free_plan(),
            reason_code: None,
            stripe_feedback: None,
            stripe_reason: None,
            internal_reason: None.into(),
            comment: None.into(),
            period_end: DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap(),
            was_trialing: false,
            mrr_amount_cents: 0,
            tenure_days: 0,
            license_key_type: None,
            defaulted: false,
        });
    }

    #[test]
    fn checkout_completed_round_trip_paid() {
        round_trip(BillingOperation::CheckoutCompleted {
            plan: get_free_plan(),
            included_sites: Some(3),
            included_seats: Some(5),
            mrr_amount_cents: 4900,
            is_trialing: false,
            next_renewal_at: DateTime::<Utc>::from_timestamp(1_800_000_000, 0),
        });
    }

    #[test]
    fn checkout_completed_round_trip_trialing() {
        round_trip(BillingOperation::CheckoutCompleted {
            plan: get_free_plan(),
            included_sites: Some(3),
            included_seats: Some(5),
            mrr_amount_cents: 4900,
            is_trialing: true,
            next_renewal_at: DateTime::<Utc>::from_timestamp(1_800_000_000, 0),
        });
    }

    #[test]
    fn cancellation_initiated_round_trip_with_stripe_details() {
        round_trip(BillingOperation::CancellationInitiated {
            plan: Some(get_free_plan()),
            reason_code: None,
            stripe_feedback: Some(CancellationDetailsFeedback::TooExpensive),
            stripe_reason: Some(CancellationDetailsReason::CancellationRequested),
            comment: Some("not for me".to_string()).into(),
            save_offer_shown: vec![],
            save_offer_redeemed: None,
            planned_period_end: DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap(),
            subscription_id: String::new(),
        });
    }

    #[test]
    fn cancellation_initiated_round_trip_all_none() {
        round_trip(BillingOperation::CancellationInitiated {
            plan: None,
            reason_code: None,
            stripe_feedback: None,
            stripe_reason: None,
            comment: None.into(),
            save_offer_shown: vec![],
            save_offer_redeemed: None,
            planned_period_end: DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap(),
            subscription_id: String::new(),
        });
    }

    #[test]
    fn cancellation_feedback_provided_round_trip() {
        round_trip(BillingOperation::CancellationFeedbackProvided {
            stripe_feedback: Some(CancellationDetailsFeedback::TooExpensive),
            stripe_reason: Some(CancellationDetailsReason::CancellationRequested),
            comment: Some("test 6/18".to_string()).into(),
        });
    }

    #[test]
    fn payment_failed_round_trip() {
        round_trip(BillingOperation::PaymentFailed {
            invoice_id: "in_123".to_string().into(),
            amount_cents: 9900,
            plan: get_free_plan(),
            attempt_count: 3,
        });
    }

    #[test]
    fn payment_recovered_round_trip() {
        round_trip(BillingOperation::PaymentRecovered {
            invoice_id: "in_456".to_string().into(),
            amount_cents: 9900,
            plan: get_free_plan(),
            attempt_count: 2,
            next_renewal_at: DateTime::<Utc>::from_timestamp(1_800_000_000, 0),
        });
    }

    #[test]
    fn stripe_customer_created_round_trip() {
        round_trip(BillingOperation::StripeCustomerCreated {
            customer_id: "cus_abc123".to_string().into(),
            adopted: false,
        });
    }

    #[test]
    fn an_ended_subscription_lapses_on_the_plan_it_carries() {
        use crate::server::billing::plans::get_enterprise_plan;
        use crate::server::billing::types::base::PlanStatus;

        // Cancelling a paid plan leaves the org on that plan, lapsed: the
        // analytics plan label stays, and the implied status is what makes
        // the org read-only.
        let cancelled = BillingOperation::SubscriptionCancelled {
            plan: get_enterprise_plan(),
            reason_code: None,
            stripe_feedback: None,
            stripe_reason: None,
            internal_reason: None.into(),
            comment: None.into(),
            period_end: DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap(),
            was_trialing: false,
            mrr_amount_cents: 0,
            tenure_days: 10,
            license_key_type: None,
            defaulted: false,
        };
        assert_eq!(cancelled.resulting_plan_id(), Some("Enterprise"));
        assert_eq!(cancelled.implied_status(), Some(PlanStatus::Cancelled));

        // A converted trial keeps the paid plan it carries, live.
        let trial_won = BillingOperation::TrialEnded {
            plan: get_enterprise_plan(),
            next_renewal_at: DateTime::<Utc>::from_timestamp(1_800_000_000, 0),
        };
        assert_eq!(trial_won.resulting_plan_id(), Some("Enterprise"));
        assert_eq!(trial_won.implied_status(), Some(PlanStatus::Active));

        // Non-downgrade events return the plan they carry.
        let checkout = BillingOperation::CheckoutCompleted {
            plan: get_enterprise_plan(),
            included_sites: None,
            included_seats: None,
            mrr_amount_cents: 4900,
            is_trialing: false,
            next_renewal_at: None,
        };
        assert_eq!(checkout.resulting_plan_id(), Some("Enterprise"));

        // Events with no plan return None.
        assert_eq!(
            BillingOperation::PaymentMethodAdded.resulting_plan_id(),
            None
        );
    }

    #[test]
    fn reactivated_round_trip() {
        round_trip(BillingOperation::Reactivated {
            trialing: false,
            next_renewal_at: DateTime::<Utc>::from_timestamp(1_800_000_000, 0),
            subscription_id: String::new(),
        });
    }

    #[test]
    fn plan_changed_round_trip() {
        round_trip(BillingOperation::PlanChanged {
            from: get_free_plan(),
            to: get_free_plan(),
            is_downgrade: false,
            next_renewal_at: DateTime::<Utc>::from_timestamp(1_800_000_000, 0),
            license_key_type: Some(LicenseKeyType::Online),
        });
    }

    /// Ledger rows written before the segmentation fields existed carry no
    /// such keys, and still have to read back.
    #[test]
    fn events_recorded_before_the_segmentation_fields_still_deserialize() {
        for op in [
            BillingOperation::PlanChanged {
                from: get_free_plan(),
                to: get_free_plan(),
                is_downgrade: false,
                next_renewal_at: None,
                license_key_type: None,
            },
            BillingOperation::CancellationInitiated {
                plan: None,
                reason_code: None,
                stripe_feedback: None,
                stripe_reason: None,
                comment: None.into(),
                save_offer_shown: vec![],
                save_offer_redeemed: None,
                planned_period_end: DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap(),
                subscription_id: String::new(),
            },
        ] {
            let mut json = serde_json::to_value(&op).expect("serialize");
            strip_key(&mut json, "license_key_type");
            strip_key(&mut json, "plan");
            let back: BillingOperation = serde_json::from_value(json).expect("deserialize");
            assert_eq!(op, back);
        }
    }

    fn strip_key(value: &mut serde_json::Value, key: &str) {
        if let serde_json::Value::Object(map) = value {
            map.remove(key);
            for child in map.values_mut() {
                strip_key(child, key);
            }
        }
    }

    #[test]
    fn trial_ended_round_trip() {
        round_trip(BillingOperation::TrialEnded {
            plan: get_free_plan(),
            next_renewal_at: DateTime::<Utc>::from_timestamp(1_800_000_000, 0),
        });
    }

    /// The Stripe ids carried for the log stay out of what PostHog receives.
    #[test]
    fn log_only_billing_fields_stay_out_of_event_properties() {
        use crate::server::auth::middleware::auth::AuthenticatedEntity;
        use crate::server::shared::events::traits::{Event, OrgScope};

        let event = Event::new(
            OrgScope {
                organization_id: Uuid::new_v4(),
            },
            BillingOperation::DiscountApplied {
                percent_off: 20,
                expires_at: DateTime::<Utc>::from_timestamp(1_800_000_000, 0).unwrap(),
                subscription_id: "sub_log_only".to_string(),
                discount_ids: vec!["di_log_only".to_string()],
            },
            AuthenticatedEntity::System,
        );

        let properties = serde_json::to_string(&event.properties(None)).expect("serialize");
        assert!(!properties.contains("sub_log_only"), "{properties}");
        assert!(!properties.contains("di_log_only"), "{properties}");
        assert!(properties.contains("percent_off"), "{properties}");
    }

    /// Events are logged as JSON via `Display`. A reset or verification token in that line
    /// lets anyone who reads the logs take over the account, so it must render redacted.
    #[test]
    fn logged_auth_events_do_not_contain_the_token() {
        use crate::server::auth::middleware::auth::AuthenticatedEntity;
        use crate::server::shared::events::traits::{AuthScope, Event};

        let token = "reset-token-3f9a1c";
        let event = Event::new(
            AuthScope {
                user_id: None,
                organization_id: None,
                ip_address: "127.0.0.1".parse().unwrap(),
                user_agent: None,
            },
            AuthOperation::PasswordResetRequested {
                email_and_token: EmailAndToken {
                    email: "owner@example.test".parse().unwrap(),
                    token: token.to_string().into(),
                },
            },
            AuthenticatedEntity::Anonymous,
        );

        let line = event.to_string();
        assert!(!line.contains(token), "{line}");
        assert!(line.contains("owner@example.test"), "{line}");
        assert!(!format!("{event:?}").contains(token));
    }
}
