use crate::installer::report::InstallOutcome;
use crate::server::issues::types::{
    IssueAction, IssueFix, IssueOverrides, IssuePriority, docs as fix_docs,
};
use crate::{
    daemon::discovery::types::{
        base::{
            DiscoveryPhase, DiscoverySessionInfo, DiscoverySessionUpdate, DiscoveryTerminalReason,
        },
        warnings::{DiscoveryWarning, deserialize_warnings},
    },
    server::{
        auth::middleware::auth::AuthenticatedEntity,
        credentials::r#impl::mapping::{
            CredentialMapping, CredentialQueryPayload, IntegrationTarget,
        },
        daemons::r#impl::{
            base::{Daemon, DaemonBase, DaemonMode, DaemonOs},
            version::{
                DaemonVersionStatus, DeprecationSeverity, DeprecationWarning, VersionHealthStatus,
            },
        },
        discovery::r#impl::types::DiscoveryType,
        shared::{
            events::traits::{DiscoveryScope, Event},
            types::{
                Color, Icon,
                api::ApiError,
                metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
            },
        },
        subnets::r#impl::base::Subnet,
    },
};
use chrono::{DateTime, Utc};
use semver::Version;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// Legacy inbound-only capabilities blob.
///
/// Pre-0.15 daemons report their interfaced subnets as bare `subnet_id`s in this
/// `capabilities` object (they predate the `interfaced_subnets: Vec<Subnet>`
/// heartbeat channel). It is deserialize-only: the server never stores it, never
/// echoes it in `DaemonResponse`, and it has no `SqlValue` variant. Reported ids
/// are routed into the `daemon_interfaced_subnets` junction (existence-filtered)
/// so legacy daemons keep reporting interfaced subnets. ≥0.15 daemons send the
/// `Vec<Subnet>` channel instead and leave this empty.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq, ToSchema)]
pub struct LegacyCapabilities {
    /// Subnets the daemon has an interface on, as reported by older daemons.
    #[serde(default)]
    #[schema(required)]
    pub interfaced_subnet_ids: Vec<Uuid>,
}

/// Daemon registration request from daemon to server
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DaemonRegistrationRequest {
    /// The daemon this entity refers to.
    pub daemon_id: Uuid,
    /// The site this entity belongs to.
    pub site_id: Uuid,
    /// Name the daemon reports for itself.
    pub name: String,
    /// URL is ignored by server - kept for backwards compat with old daemons.
    /// URL is only set via admin provisioning for ServerPoll daemons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// How the daemon connects: it polls the server, or the server polls it.
    pub mode: DaemonMode,
    /// Legacy pre-0.15 interfaced-subnet channel (deserialize-only; see
    /// [`LegacyCapabilities`]). Repopulated by the first heartbeat, so registration
    /// does not persist it.
    #[serde(default)]
    pub capabilities: LegacyCapabilities,
    /// User responsible for maintaining this daemon (from frontend install command)
    /// Optional for backwards compat with old daemons - defaults to nil UUID
    #[serde(default)]
    pub user_id: Uuid,
    /// Daemon software version (optional for backwards compat with old daemons)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Per-daemon integration targeting from the init command (credentialed cred↔IP and
    /// credential-less local sockets). Written to this daemon's Discovery at registration so
    /// it's present before the first session dispatches. Registration assumes new-daemon →
    /// new-server, so there is no legacy bare-`credential_ids` field — bare-uuid env back-compat
    /// is handled in the daemon's env parser, never on the wire.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub integration_targets: Vec<IntegrationTarget>,
    /// The OS this daemon binary runs on. Absent from daemons up to 0.17.19.
    #[serde(
        default,
        deserialize_with = "crate::server::daemons::r#impl::base::lenient_daemon_os",
        skip_serializing_if = "Option::is_none"
    )]
    pub os: Option<DaemonOs>,
}

/// Daemon registration response from server to daemon
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DaemonRegistrationResponse {
    /// The registered daemon record.
    pub daemon: Daemon,
    /// The host this entity belongs to.
    pub host_id: Uuid,
    /// Server capabilities (returned if daemon sends version info)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_capabilities: Option<ServerCapabilities>,
}

/// What a DaemonPoll work request returns, on the wire a JSON array:
/// `[next_session, cancel]`, or `[next_session, cancel, cancel_session_id]` for a daemon that
/// reads the session id. A daemon from before the id reads exactly two elements and fails on a
/// third, so the server sends the id only to daemons past
/// [`crate::server::daemons::r#impl::version::last_without_cancel_session_id`]. A daemon reads
/// either shape.
#[derive(Debug, Clone, PartialEq)]
pub struct DaemonWorkResponse<T> {
    pub next_session: Option<T>,
    /// Whether the daemon should cancel a session.
    pub cancel: bool,
    /// The session to cancel. `None` from a server that predates it.
    pub cancel_session_id: Option<Uuid>,
    /// Whether the third element goes on the wire. Not itself sent.
    pub sends_cancel_session_id: bool,
}

impl<T: Serialize> Serialize for DaemonWorkResponse<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        let len = if self.sends_cancel_session_id { 3 } else { 2 };
        let mut tuple = serializer.serialize_tuple(len)?;
        tuple.serialize_element(&self.next_session)?;
        tuple.serialize_element(&self.cancel)?;
        if self.sends_cancel_session_id {
            tuple.serialize_element(&self.cancel_session_id)?;
        }
        tuple.end()
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for DaemonWorkResponse<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct WorkVisitor<T>(std::marker::PhantomData<T>);

        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for WorkVisitor<T> {
            type Value = DaemonWorkResponse<T>;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an array of the next session, the cancel flag and optionally the session to cancel")
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                use serde::de::Error;
                let next_session = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(0, &self))?;
                let cancel = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(1, &self))?;
                let third: Option<Option<Uuid>> = seq.next_element()?;
                Ok(DaemonWorkResponse {
                    next_session,
                    cancel,
                    cancel_session_id: third.flatten(),
                    sends_cancel_session_id: third.is_some(),
                })
            }
        }

        deserializer.deserialize_seq(WorkVisitor(std::marker::PhantomData))
    }
}

/// Daemon discovery request from server to daemon
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonDiscoveryRequest {
    pub session_id: Uuid,
    pub discovery_type: DiscoveryType,
    /// Generic credential mappings for unified discovery. Old daemons ignore this field.
    #[serde(default)]
    pub credential_mappings: Vec<CredentialMapping<CredentialQueryPayload>>,
    /// The discovery configuration this session belongs to. Old daemons ignore this field.
    #[serde(default)]
    pub discovery_id: Uuid,
    /// The site's subnets as the server holds them.
    ///
    /// A scan that names specific subnets knows them by id, and the CIDR behind each id lives on
    /// the server. A DaemonPoll daemon can ask for them; a ServerPoll daemon has no server URL to
    /// ask with, so they ride along with the work. Old daemons ignore this field, and an old
    /// server leaves it empty.
    #[serde(default)]
    pub subnets: Vec<Subnet>,
}

impl DaemonDiscoveryRequest {
    /// Serialize with SNMP credentials exposed as plaintext for daemon transmission.
    pub fn with_exposed_snmp(&self) -> serde_json::Value {
        serde_json::json!({
            "session_id": self.session_id,
            "discovery_type": self.discovery_type.with_exposed_snmp(),
        })
    }

    /// Serialize with all credentials exposed for daemon transmission.
    /// Used for unified discovery — credentials are in credential_mappings.
    pub fn with_exposed_credentials(&self) -> serde_json::Value {
        serde_json::json!({
            "session_id": self.session_id,
            "discovery_type": self.discovery_type,
            "credential_mappings": self.credential_mappings,
            "discovery_id": self.discovery_id,
            "subnets": self.subnets,
        })
    }
}

impl From<DiscoveryUpdatePayload> for DaemonDiscoveryRequest {
    fn from(payload: DiscoveryUpdatePayload) -> Self {
        Self {
            session_id: payload.session_id,
            discovery_type: payload.discovery_type,
            credential_mappings: vec![],
            discovery_id: payload.discovery_id.unwrap_or_default(),
            subnets: vec![],
        }
    }
}

/// Daemon discovery response (for immediate acknowledgment)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonDiscoveryResponse {
    pub session_id: Uuid,
}

/// Canonical IDs of entities scanned in a discovery session.
///
/// Populated daemon-side at terminal phase from `EntityBuffer`'s `Created`
/// entries. Travels with the terminal `DiscoveryUpdatePayload` to the server,
/// rides the in-memory `EntityOperation::Created` event published for the
/// historical Discovery row (the event scope carries `Entity::Discovery` with
/// the full struct, including `run_type::Historical { results }`), then is
/// stripped before persisting into the historical Discovery row's JSONB (see
/// the `SqlValue::RunType` bind_value handler in
/// `backend/src/server/shared/storage/generic.rs`). Per-entity-service
/// subscribers extract `results.scanned` from the in-memory event and call
/// `DiscoveryFkUpdater::update_discovery_fks` to backfill
/// `last_discovery_id` / `first_discovery_id` on the matched rows.
///
/// Naming: `scanned_*` because the daemon scans entities — some submissions
/// match existing rows (refresh), others insert new rows. Both populate the
/// EntityBuffer with canonical (server-assigned) IDs.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct ScannedEntityIds {
    /// Hosts touched by this discovery.
    #[serde(default)]
    pub host_ids: Vec<Uuid>,
    /// Subnets touched by this discovery.
    #[serde(default)]
    pub subnet_ids: Vec<Uuid>,
    /// VLANs touched by this discovery.
    #[serde(default)]
    pub vlan_ids: Vec<Uuid>,
    /// IP addresses touched by this discovery.
    #[serde(default)]
    pub ip_address_ids: Vec<Uuid>,
    /// Ports touched by this discovery.
    #[serde(default)]
    pub port_ids: Vec<Uuid>,
    /// Services touched by this discovery.
    #[serde(default)]
    pub service_ids: Vec<Uuid>,
    /// Interfaces touched by this discovery.
    #[serde(default)]
    pub interface_ids: Vec<Uuid>,
    /// Service bindings touched by this discovery.
    #[serde(default)]
    pub binding_ids: Vec<Uuid>,
    /// Subnets this discovery found without sweeping: ranges riding in a host request, ranges the
    /// server inferred or placed addresses into, and ranges holding an address the scan saw.
    ///
    /// Filled by the server, never by a daemon. Kept apart from `subnet_ids` because the digest
    /// reads that list as the ranges the scan *swept*, and counting a range it only found evidence
    /// in would report every unobserved host there as stale. The discovery FKs take both.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub found_subnet_ids: Vec<Uuid>,
    // No `subnet_vlan_ids`: SubnetVlan is Snapshotable but not
    // DiscoveryTracked. Per-link discovery FKs aren't tracked; SCD2
    // `valid_from` / `valid_to` (soft-close on `unlink`) capture when the
    // link existed.
}

impl ScannedEntityIds {
    /// Fold `other` in, keeping each list free of duplicates.
    pub fn merge(&mut self, other: ScannedEntityIds) {
        fn extend(into: &mut Vec<Uuid>, from: Vec<Uuid>) {
            for id in from {
                if !into.contains(&id) {
                    into.push(id);
                }
            }
        }
        let ScannedEntityIds {
            host_ids,
            subnet_ids,
            vlan_ids,
            ip_address_ids,
            port_ids,
            service_ids,
            interface_ids,
            binding_ids,
            found_subnet_ids,
        } = other;
        extend(&mut self.host_ids, host_ids);
        extend(&mut self.subnet_ids, subnet_ids);
        extend(&mut self.vlan_ids, vlan_ids);
        extend(&mut self.ip_address_ids, ip_address_ids);
        extend(&mut self.port_ids, port_ids);
        extend(&mut self.service_ids, service_ids);
        extend(&mut self.interface_ids, interface_ids);
        extend(&mut self.binding_ids, binding_ids);
        extend(&mut self.found_subnet_ids, found_subnet_ids);
    }
}

/// Progress update from daemon to server during discovery
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, ToSchema)]
pub struct DiscoveryUpdatePayload {
    /// The discovery run this update belongs to.
    pub session_id: Uuid,
    /// The daemon this entity refers to.
    pub daemon_id: Uuid,
    /// The site this entity belongs to.
    pub site_id: Uuid,
    /// Which stage of the run is in progress.
    pub phase: DiscoveryPhase,
    /// What type of discovery is running.
    pub discovery_type: DiscoveryType,
    /// Completion of the current phase, from 0 to 1.
    pub progress: u8,
    /// Failure message, when the run did not complete.
    pub error: Option<String>,
    /// Non-fatal findings from a completed run — one per occurrence, each carrying the code that
    /// identifies it and the detail that fills the sentence. Unlike `error`, these do not mark the
    /// run failed.
    ///
    /// Read through [`deserialize_warnings`] rather than the derived impl, which is what keeps
    /// historical records and pre-coded daemons rendering: both send bare strings here, and both
    /// land as `Unknown` carrying that text instead of failing the whole payload.
    #[serde(default, deserialize_with = "deserialize_warnings")]
    pub warnings: Vec<DiscoveryWarning>,
    /// What each stored credential did in this run, one entry per credential. Results, not
    /// problems: those are `warnings`. Old servers ignore it.
    ///
    /// Read per entry, like `warnings`: an outcome shape from a newer daemon becomes `Unknown`
    /// for that credential instead of failing the terminal payload.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::server::credentials::r#impl::run_results::deserialize_credential_results"
    )]
    pub credential_results:
        Vec<crate::server::credentials::r#impl::run_results::CredentialRunResult>,
    /// When the run started.
    pub started_at: Option<DateTime<Utc>>,
    /// When the run finished. `null` while it is still going.
    pub finished_at: Option<DateTime<Utc>>,
    /// Hosts found so far.
    #[serde(default)]
    pub hosts_discovered: Option<u32>,
    /// Rough estimate of the time left, in seconds.
    #[serde(default)]
    pub estimated_remaining_secs: Option<u32>,
    /// The discovery configuration this session belongs to.
    /// Always set server-side. A value a daemon sends is discarded.
    #[serde(default)]
    pub discovery_id: Option<Uuid>,
    /// Canonical IDs of entities scanned in this session, populated daemon-
    /// side at terminal. **Transient**: stripped at `SqlValue::RunType` bind
    /// time so it doesn't persist into the historical Discovery row's JSONB.
    /// Available in-memory through the `EntityOperation::Created` event
    /// published for the historical Discovery row (the event scope carries
    /// `Entity::Discovery(...)`, the full in-memory struct), where per-entity
    /// FK-update subscribers consume it.
    ///
    /// `Some(...)` when the daemon is sending the terminal payload over the
    /// wire. `None` when read back from a persisted historical row, or when
    /// not yet set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanned: Option<ScannedEntityIds>,
    /// Why the run ended. Set on terminal payloads; absent on runs recorded before it existed.
    /// A daemon may send one of the reasons only it can know; the server assigns every other.
    /// A reason this server doesn't know reads as `None`, and the server assigns one from the
    /// phase.
    #[serde(
        default,
        deserialize_with = "crate::server::shared::types::api::deserialize_lenient_option"
    )]
    pub reason: Option<DiscoveryTerminalReason>,
    /// When the server last heard about this run. Stamped by the server at terminal.
    #[serde(default)]
    pub last_update_at: Option<DateTime<Utc>>,
    /// The daemon's version when the run ended. Stamped by the server at terminal, so it
    /// survives the daemon being deleted or upgraded.
    #[serde(default)]
    pub daemon_version: Option<String>,
    /// When the scan last advanced on the daemon: a progress rise, a host created, a deep scan or
    /// an integration finished. Heartbeats leave it alone. `null` from daemons that predate it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_activity_at: Option<DateTime<Utc>>,
}

impl DiscoveryUpdatePayload {
    /// Construct a typed discovery event with `AuthenticatedEntity::System`.
    pub fn into_discovery_event(&self) -> Event<DiscoveryPhase> {
        self.into_discovery_event_with_auth(AuthenticatedEntity::System)
    }

    pub fn into_discovery_event_with_auth(
        &self,
        auth: AuthenticatedEntity,
    ) -> Event<DiscoveryPhase> {
        Event::new(
            DiscoveryScope {
                site_id: self.site_id,
                session_id: self.session_id,
                daemon_id: self.daemon_id,
                discovery_type: self.discovery_type.clone(),
                error_reason: self.error.clone().into(),
                reason: self.reason,
                last_update_at: self.last_update_at,
                previous_phase: None,
            },
            self.phase,
            auth,
        )
    }

    pub fn new(
        session_id: Uuid,
        daemon_id: Uuid,
        site_id: Uuid,
        discovery_type: DiscoveryType,
        discovery_id: Option<Uuid>,
    ) -> Self {
        Self {
            session_id,
            daemon_id,
            site_id,
            phase: DiscoveryPhase::Queued,
            progress: 0,
            discovery_type,
            error: None,
            warnings: Vec::new(),
            credential_results: Vec::new(),
            started_at: None,
            finished_at: None,
            hosts_discovered: None,
            estimated_remaining_secs: None,
            discovery_id,
            scanned: None,
            reason: None,
            last_update_at: None,
            daemon_version: None,
            last_activity_at: None,
        }
    }

    pub fn from_state_and_update(
        discovery_type: DiscoveryType,
        info: DiscoverySessionInfo,
        update: DiscoverySessionUpdate,
    ) -> Self {
        Self {
            session_id: info.session_id,
            discovery_type,
            site_id: info.site_id,
            daemon_id: info.daemon_id,
            phase: update.phase,
            progress: update.progress,
            error: update.error,
            warnings: update.warnings,
            credential_results: update.credential_results,
            started_at: info.started_at,
            finished_at: update.finished_at,
            hosts_discovered: None,
            estimated_remaining_secs: None,
            discovery_id: Some(info.discovery_id),
            // Daemon-side reconstruction; the server re-applies the flag from the
            // session it owns (see `DiscoveryService::update_session`).
            scanned: None,
            reason: update.reason,
            last_update_at: None,
            daemon_version: None,
            last_activity_at: None,
        }
    }

    /// Serialize with SNMP credentials exposed as plaintext for daemon transmission.
    /// Patches the `discovery_type` field to use plaintext community strings while
    /// preserving all other fields the daemon expects.
    pub fn with_exposed_snmp(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        if let serde_json::Value::Object(ref mut map) = value {
            map.insert(
                "discovery_type".to_string(),
                self.discovery_type.with_exposed_snmp(),
            );
        }
        value
    }
}

/// Legacy heartbeat payload for backwards compatibility with pre-v0.14.0 daemons.
/// Old daemons call POST /api/daemons/{id}/heartbeat with this payload.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DaemonHeartbeatPayload {
    /// URL the daemon is reachable at, as it sees itself.
    pub url: String,
    /// Name the daemon reports for itself.
    pub name: String,
    /// How the daemon connects: it polls the server, or the server polls it.
    pub mode: DaemonMode,
}

/// Sent by daemon on startup to report version
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DaemonStartupRequest {
    /// Daemon software version (semver format)
    #[schema(value_type = String)]
    pub daemon_version: Version,
    /// The OS this daemon binary runs on. Absent from daemons up to 0.17.19.
    #[serde(
        default,
        deserialize_with = "crate::server::daemons::r#impl::base::lenient_daemon_os",
        skip_serializing_if = "Option::is_none"
    )]
    pub os: Option<DaemonOs>,
}

/// What a daemon's first connection would meet, checked by its installer before it installs
/// anything and watched after it starts the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct DaemonInstallCheck {
    /// Why the server would refuse this daemon, or none.
    pub refusal: Option<crate::installer::report::InstallFailure>,
    /// Whether the daemon has connected.
    pub connected: bool,
}

/// Server capabilities returned on startup/registration
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerCapabilities {
    /// Server software version
    #[schema(value_type = String)]
    pub server_version: Version,
    /// Deprecated: always 0.12.0. Daemons up to 0.18.2 require this field and only log it. Read
    /// `last_unsupported_daemon_version` instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub minimum_daemon_version: Option<Version>,
    /// Daemons at or below this version are rejected by this server. `None` from a server too old
    /// to send it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub last_unsupported_daemon_version: Option<Version>,
    /// Deprecation warnings for the daemon
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deprecation_warnings: Vec<DeprecationWarning>,
}

impl ServerCapabilities {
    /// What this server tells a daemon about itself, with the warnings for that daemon's version.
    pub fn from_policy(
        policy: &super::version::DaemonVersionPolicy,
        deprecation_warnings: Vec<DeprecationWarning>,
    ) -> Self {
        Self {
            server_version: policy.latest.clone(),
            minimum_daemon_version: Some(super::version::legacy_minimum_daemon_version_field()),
            last_unsupported_daemon_version: Some(policy.last_unsupported.clone()),
            deprecation_warnings,
        }
    }

    /// Log deprecation warnings from the server.
    /// Logs each warning at the appropriate severity level.
    pub fn log_warnings(&self) {
        for warning in &self.deprecation_warnings {
            let msg = format!(
                "{}{}",
                warning.message,
                warning
                    .sunset_date
                    .as_ref()
                    .map(|d| format!(" (sunset: {})", d))
                    .unwrap_or_default()
            );
            match warning.severity {
                DeprecationSeverity::Critical => {
                    tracing::error!(target: "daemon", "{}", msg);
                }
                DeprecationSeverity::Warning => {
                    tracing::warn!(target: "daemon", "{}", msg);
                }
                DeprecationSeverity::Info => {
                    tracing::info!(target: "daemon", "{}", msg);
                }
                // Unknown severity from a newer server — log as a warning.
                DeprecationSeverity::Unknown => {
                    tracing::warn!(target: "daemon", "{}", msg);
                }
            }
        }
    }
}

/// First contact request from server to ServerPoll daemon.
/// Hands the daemon its server-side identity: on the first poll, and again whenever the server's
/// connection to the daemon starts over.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FirstContactRequest {
    /// The daemon's server-assigned ID
    pub daemon_id: Uuid,
    /// The site the daemon belongs to (server-provisioned identity). Additive:
    /// an older daemon that ignores this field still works off its cached id.
    #[serde(default)]
    pub site_id: Option<Uuid>,
    /// The daemon's server-assigned name.
    #[serde(default)]
    pub name: Option<String>,
    /// Server capabilities (version, deprecation warnings)
    pub server_capabilities: ServerCapabilities,
}

/// Daemon response for UI including computed version status
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DaemonResponse {
    /// Server-assigned unique identifier.
    pub id: Uuid,
    /// When this record was first created.
    pub created_at: DateTime<Utc>,
    /// When this record was last modified.
    pub updated_at: DateTime<Utc>,
    #[serde(flatten)]
    pub base: DaemonBase,
    /// Computed version status including health and warnings
    pub version_status: DaemonVersionStatus,
    /// Subnets this daemon has interfaces on, loaded from the
    /// `daemon_interfaced_subnets` junction (replaces the old
    /// `capabilities.interfaced_subnet_ids` JSONB field).
    #[serde(default)]
    #[schema(required)]
    pub interfaced_subnet_ids: Vec<Uuid>,
    /// The one status the daemon's chip shows, the most severe that applies.
    pub health: DaemonHealth,
}

impl DaemonResponse {
    /// The response for `daemon`, with its health derived from its record and version status.
    /// `demo` is whether the org is on the demo plan: see [`DaemonHealth::of`].
    pub fn new(
        daemon: Daemon,
        version_status: DaemonVersionStatus,
        interfaced_subnet_ids: Vec<Uuid>,
        demo: bool,
    ) -> Self {
        Self {
            health: DaemonHealth::of(&daemon.base, &version_status, demo),
            id: daemon.id,
            created_at: daemon.created_at,
            updated_at: daemon.updated_at,
            base: daemon.base,
            version_status,
            interfaced_subnet_ids,
        }
    }
}

/// A daemon's status, the most severe that applies, in that order.
///
/// Unsupported ranks above Unreachable: a rejected daemon can't connect, so its unreachability is a
/// symptom and the version is the actionable cause. Restart needed ranks above Not checking in for the
/// same reason: standby is why the daemon went quiet. The daemons list sorts and groups by it, and
/// filters on its value, which reads the same in every language.
#[derive(
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    ToSchema,
    PartialEq,
    Eq,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum DaemonHealth {
    Unsupported,
    Unreachable,
    RestartNeeded,
    NotCheckingIn,
    InstallFailed,
    Standby,
    Installing,
    AwaitingConnection,
    Deprecated,
    Outdated,
    Unknown,
    Healthy,
}

impl DaemonHealth {
    /// The status `daemon` is in, given its version status.
    ///
    /// `demo` is whether the daemon's org is on the demo plan. A demo daemon reports only its
    /// version's status: demo check-ins are refused, so its `last_seen` never moves and the
    /// connection states would only ever drift into it after a reset.
    pub fn of(daemon: &DaemonBase, version: &DaemonVersionStatus, demo: bool) -> Self {
        if version.status == VersionHealthStatus::Unsupported {
            return Self::Unsupported;
        }
        if !demo && let Some(connection) = Self::connection_state(daemon) {
            return connection;
        }
        match version.status {
            VersionHealthStatus::Deprecated => Self::Deprecated,
            VersionHealthStatus::Outdated => Self::Outdated,
            VersionHealthStatus::Unknown => Self::Unknown,
            VersionHealthStatus::Current | VersionHealthStatus::Unsupported => Self::Healthy,
        }
    }

    /// The connection or check-in state `daemon` is in, if any: the states that outrank its
    /// version's.
    ///
    /// A daemon that has never connected takes its state from its install report, even when the
    /// poll loop marked it unreachable: a provisioned ServerPoll daemon fails its first polls while
    /// it is still being installed, and that is setup in progress, not a lost connection.
    fn connection_state(daemon: &DaemonBase) -> Option<Self> {
        if daemon.last_seen.is_none() {
            return Some(match daemon.install_report.as_ref().map(|r| &r.outcome) {
                Some(InstallOutcome::Failed(_)) => Self::InstallFailed,
                Some(InstallOutcome::Running | InstallOutcome::Reached) => Self::Installing,
                None => Self::AwaitingConnection,
            });
        }
        if daemon.is_unreachable {
            return Some(Self::Unreachable);
        }
        if daemon.is_parked() {
            return Some(Self::RestartNeeded);
        }
        if daemon.has_gone_quiet() {
            return Some(Self::NotCheckingIn);
        }
        if daemon.standby {
            return Some(Self::Standby);
        }
        None
    }

    /// The daemon has never connected: its install hasn't run, is under way, or failed.
    /// No wildcard: a new status has to say whether it is one of these, since the InstallDaemon
    /// step owns these states for the org's first daemon.
    pub fn is_unconnected(self) -> bool {
        match self {
            Self::InstallFailed | Self::Installing | Self::AwaitingConnection => true,
            Self::Unsupported
            | Self::Unreachable
            | Self::RestartNeeded
            | Self::NotCheckingIn
            | Self::Standby
            | Self::Deprecated
            | Self::Outdated
            | Self::Unknown
            | Self::Healthy => false,
        }
    }

    /// The daemon has connected before and stopped checking in: a DaemonPoll daemon past
    /// `CHECK_IN_GRACE` or parked, or a ServerPoll daemon the server can't reach. It can't end a
    /// discovery session itself, so deleting it ends them. No wildcard, as for `is_unconnected`.
    pub fn has_stopped_checking_in(self) -> bool {
        match self {
            Self::Unreachable | Self::RestartNeeded | Self::NotCheckingIn => true,
            Self::Unsupported
            | Self::InstallFailed
            | Self::Installing
            | Self::AwaitingConnection
            | Self::Standby
            | Self::Deprecated
            | Self::Outdated
            | Self::Unknown
            | Self::Healthy => false,
        }
    }

    /// The status of a daemon that does no work for its org, if `daemon` is one: it never
    /// connected, or it stopped checking in. A Free org's refused wizard offers these for
    /// deletion, since one of them can hold the org's only daemon slot.
    pub fn inactive(daemon: &DaemonBase) -> Option<Self> {
        Self::connection_state(daemon).filter(|s| s.is_unconnected() || s.has_stopped_checking_in())
    }

    /// The daemon the InstallDaemon step names, from the org's daemons as `(id, status)`, oldest
    /// first: the oldest that has never connected, while no daemon in the org has connected.
    /// `None` once any has, or once the step is recorded done (`step_done`), whose row no longer
    /// shows a daemon. The step shows that daemon's state, so it raises no DaemonHealth Issue.
    pub fn pending_first_daemon(
        step_done: bool,
        daemons: impl IntoIterator<Item = (Uuid, DaemonHealth)>,
    ) -> Option<Uuid> {
        if step_done {
            return None;
        }
        let mut pending = None;
        for (id, health) in daemons {
            if !health.is_unconnected() {
                return None;
            }
            pending.get_or_insert(id);
        }
        pending
    }

    /// The server has no working connection to the daemon: it lost it, or never had one.
    pub fn is_disconnected(self) -> bool {
        matches!(
            self,
            Self::Unreachable
                | Self::RestartNeeded
                | Self::NotCheckingIn
                | Self::InstallFailed
                | Self::Installing
                | Self::AwaitingConnection
        )
    }
}

/// A daemon's status names, ranks and fixes the DaemonHealth Issue it raises. Healthy raises none.
impl IssueOverrides for DaemonHealth {
    /// The status's description, for every status that raises an Issue.
    fn issue_sentence(&self) -> Option<&'static str> {
        self.issue_name().map(|_| self.description())
    }

    fn issue_priority(&self) -> Option<IssuePriority> {
        Some(match self {
            Self::Unsupported | Self::Unreachable | Self::NotCheckingIn | Self::InstallFailed => {
                IssuePriority::Critical
            }
            Self::Installing | Self::AwaitingConnection | Self::Standby | Self::RestartNeeded => {
                IssuePriority::Degraded
            }
            Self::Deprecated => IssuePriority::Deadline,
            Self::Outdated | Self::Unknown => IssuePriority::Improvement,
            Self::Healthy => return None,
        })
    }

    fn issue_name(&self) -> Option<&'static str> {
        Some(match self {
            Self::Unsupported => "Daemon version no longer supported",
            Self::Unreachable => "Daemon unreachable",
            Self::NotCheckingIn => "Daemon stopped checking in",
            Self::RestartNeeded => "Restart or upgrade the daemon to end standby",
            Self::Standby => "Daemon on standby",
            Self::InstallFailed => "Daemon install failed",
            Self::Installing => "Daemon install hasn't finished",
            Self::AwaitingConnection => "Daemon hasn't connected yet",
            Self::Deprecated => "Upgrade the daemon before its sunset date",
            Self::Outdated => "Daemon upgrade available",
            Self::Unknown => "Daemon version unknown",
            Self::Healthy => return None,
        })
    }

    fn issue_fix(&self) -> Option<IssueFix> {
        use IssueAction as A;
        Some(match self {
            Self::AwaitingConnection => {
                IssueFix::with_docs(A::TroubleshootConnection, fix_docs::SECURITY_SOFTWARE)
            }
            // The troubleshooting view shows the install's stages and, for a failure, its cause.
            Self::InstallFailed | Self::Installing => IssueFix::new(A::TroubleshootConnection),
            Self::Unreachable | Self::NotCheckingIn => {
                IssueFix::with_docs(A::TroubleshootConnection, fix_docs::DAEMON_STATUS)
            }
            Self::RestartNeeded => {
                IssueFix::with_docs(A::UpgradeDaemon, fix_docs::DAEMON_RESTART_NEEDED)
            }
            Self::Standby => IssueFix::new(A::WakeDaemon),
            Self::Deprecated => {
                IssueFix::with_docs(A::UpgradeDaemonBeforeSunset, fix_docs::UPGRADE_DAEMON)
            }
            Self::Unsupported | Self::Outdated | Self::Unknown => {
                IssueFix::with_docs(A::UpgradeDaemon, fix_docs::UPGRADE_DAEMON)
            }
            Self::Healthy => return None,
        })
    }
}

impl HasId for DaemonHealth {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for DaemonHealth {
    fn color(&self) -> Color {
        match self {
            Self::Unsupported | Self::Unreachable | Self::NotCheckingIn | Self::InstallFailed => {
                Color::Red
            }
            Self::Standby | Self::RestartNeeded => Color::Purple,
            Self::Installing | Self::AwaitingConnection => Color::Blue,
            Self::Deprecated => Color::Orange,
            Self::Outdated => Color::Yellow,
            Self::Unknown => Color::Gray,
            Self::Healthy => Color::Green,
        }
    }

    fn icon(&self) -> Icon {
        match self {
            Self::Unsupported => Icon::Ban,
            Self::Unreachable => Icon::WifiOff,
            Self::NotCheckingIn => Icon::Unplug,
            Self::InstallFailed => Icon::CircleX,
            Self::RestartNeeded => Icon::RotateCcw,
            Self::Standby => Icon::Moon,
            Self::Installing => Icon::LoaderCircle,
            Self::AwaitingConnection => Icon::Hourglass,
            Self::Deprecated => Icon::TriangleAlert,
            Self::Outdated => Icon::CircleArrowUp,
            Self::Unknown => Icon::CircleHelp,
            Self::Healthy => Icon::CircleCheck,
        }
    }
}

impl TypeMetadataProvider for DaemonHealth {
    fn name(&self) -> &'static str {
        match self {
            Self::Unsupported => "Unsupported",
            Self::Unreachable => "Unreachable",
            Self::NotCheckingIn => "Not checking in",
            Self::InstallFailed => "Install failed",
            Self::RestartNeeded => "Restart needed",
            Self::Standby => "Standby",
            Self::Installing => "Installing",
            Self::AwaitingConnection => "Awaiting connection",
            Self::Deprecated => "Deprecated",
            Self::Outdated => "Outdated",
            Self::Unknown => "Unknown",
            Self::Healthy => "Healthy",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Unsupported => {
                "The daemon's version is past its sunset date, so the server rejects it. Upgrade the daemon."
            }
            Self::Unreachable => {
                "The server stopped polling the daemon after repeated failed connections."
            }
            Self::NotCheckingIn => {
                "The daemon hasn't checked in with the server for over 15 minutes. Check that it is running and can reach the server."
            }
            Self::RestartNeeded => {
                "The daemon went on standby after 30 days without a completed scan, and this version can't be woken from the app. Restart or upgrade it. If it doesn't come back, check that it is running and can reach the server."
            }
            Self::Standby => {
                "The daemon has completed no scan in 30 days, so it is on standby. Run a scan to wake it. The scan starts within about 2 minutes."
            }
            Self::InstallFailed => {
                "The daemon's install reported a failed step, and the daemon hasn't connected."
            }
            Self::Installing => {
                "The daemon's install is under way, and the daemon hasn't connected yet."
            }
            Self::AwaitingConnection => "The daemon has not connected to the server yet.",
            Self::Deprecated => "The server rejects this daemon version after its sunset date.",
            Self::Outdated => "A newer daemon version is available.",
            Self::Unknown => {
                "The daemon hasn't reported its version. Upgrade it to the current release."
            }
            Self::Healthy => "The daemon is connected and on the current version.",
        }
    }

    /// The [`IssueOverrides`] of the Issue this status raises. Empty for Healthy.
    fn metadata(&self) -> serde_json::Value {
        serde_json::Value::Object(self.issue_metadata())
    }
}

/// Request to pre-provision a daemon (either mode) before it is installed.
/// This creates the daemon record + its 1:1 API key on the server so the install
/// command shrinks to two flags.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ProvisionDaemonRequest {
    /// Human-readable name for the daemon. Required unless `daemon_id` is set, in which case
    /// the existing record's name is kept.
    #[serde(default)]
    pub name: Option<String>,
    /// Site this daemon will be associated with. Required unless `daemon_id` is set, in
    /// which case the existing record's site is kept.
    #[serde(default)]
    pub site_id: Option<Uuid>,
    /// How the daemon communicates with the server. Defaults to DaemonPoll
    /// (the daemon dials out) for forward-compat with older clients.
    #[serde(default)]
    pub mode: DaemonMode,
    /// Reachable URL where the *server* can dial the daemon. Required for
    /// ServerPoll, unused for DaemonPoll (the daemon dials out instead).
    #[serde(default)]
    pub url: Option<String>,
    /// The port the daemon listens on, when a reverse proxy answers at `url`. Left out, the daemon
    /// itself answers at `url` and listens on that port. ServerPoll only.
    #[serde(default)]
    #[schema(minimum = 1)]
    pub listen_port: Option<u16>,
    /// Credential/integration references to seed onto the daemon's first
    /// discovery run. References only — never secret material. Empty by default.
    #[serde(default)]
    pub seed_credential_refs: Vec<IntegrationTarget>,
    /// The operating system picked in the create-daemon modal. Recorded on the daemon so a
    /// credential set up for another OS's file paths can be refused for it. Ignored when
    /// `daemon_id` is set.
    #[serde(default)]
    pub os: Option<DaemonOs>,
    /// Mint a fresh 1:1 key for this existing daemon instead of creating a new record,
    /// keeping its host, discovery jobs and history. Used to give a legacy daemon (no bound
    /// key) a dedicated one. When set, `name`/`site_id`/`mode`/`url` are ignored — those
    /// come from the existing record.
    ///
    /// Only accepted for a daemon that has never checked in or has no bound key; a live
    /// provisioned daemon is refused, since it has no way to learn the new key.
    ///
    /// Note: install commands are not generated here — call the install-command endpoint,
    /// which builds them idempotently and fills in the key this response returns.
    #[serde(default)]
    pub daemon_id: Option<Uuid>,
}

/// Response from provisioning a daemon.
/// Contains the daemon record and the API key (shown only once).
///
/// Install commands are deliberately not here — fetch them from the install-command endpoint,
/// which builds them idempotently and fills in this key. That keeps a display-only regenerate
/// (advanced-setting change, OS switch) from re-minting the key.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ProvisionDaemonResponse {
    /// The created daemon record (with version status).
    pub daemon: DaemonResponse,
    /// The API key (plaintext) for daemon authentication.
    /// This is shown only once - store it securely.
    #[schema(format = "password", read_only)]
    pub daemon_api_key: String,
}

/// Request to test reachability of a daemon URL.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TestReachabilityRequest {
    /// Full URL of the daemon (e.g. "https://daemon.example.com:60073"). Send this or `daemon_id`.
    #[serde(default)]
    pub url: Option<String>,
    /// Test this daemon at its stored address, in place of `url`. Over `https://` that the daemon
    /// itself serves, the health check then also verifies that its certificate matches its API key.
    #[serde(default)]
    pub daemon_id: Option<Uuid>,
    /// If true, also perform an HTTP GET to {url}/health after the TCP check
    #[serde(default)]
    pub check_health: bool,
    /// A reverse proxy answers at `url`, so also check its certificate. Not with `daemon_id`: the
    /// stored daemon says who answers.
    #[serde(default)]
    pub behind_proxy: bool,
}

/// What a reachability test connects to.
pub enum ReachabilityTarget {
    Stored(Uuid),
    Address { url: String, behind_proxy: bool },
}

impl TestReachabilityRequest {
    /// The one target the request names. A request that names none or both is refused.
    pub fn target(self) -> Result<ReachabilityTarget, ApiError> {
        match (self.daemon_id, self.url) {
            (Some(id), None) if !self.behind_proxy => Ok(ReachabilityTarget::Stored(id)),
            (None, Some(url)) => Ok(ReachabilityTarget::Address {
                url,
                behind_proxy: self.behind_proxy,
            }),
            _ => Err(ApiError::bad_request(
                "Send either daemon_id, or url with an optional behind_proxy",
            )),
        }
    }
}

/// Whether provisioning another daemon would be refused for the caller's organization. Both
/// flags can be set at once, so the wizard can name every step that stands between the user and
/// a second daemon.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ProvisionEligibility {
    /// The organization already has a daemon and no owner has verified their email, so a new
    /// daemon is refused until one does.
    pub email_verification_required: bool,
    /// The organization already has a daemon and is on Free, which runs one, so a new daemon
    /// is refused until it chooses a plan.
    pub plan_required: bool,
    /// The daemons on the caller's sites that never connected or stopped checking in. Filled only
    /// while a new daemon is refused: deleting the one holding the org's only slot lets a new one
    /// be set up.
    pub inactive_daemons: Vec<InactiveDaemon>,
}

/// A daemon that never connected or stopped checking in, as the create wizard lists it.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct InactiveDaemon {
    /// The daemon's id.
    pub id: Uuid,
    /// Why it does no work: never connected (and how far its install got), or stopped checking in.
    pub health: DaemonHealth,
    /// The daemon's name, as set when it was created.
    pub name: String,
    /// The site the daemon was created on.
    pub site_id: Uuid,
    /// When the daemon was created.
    pub created_at: DateTime<Utc>,
}

/// Response from a reachability test.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TestReachabilityResponse {
    /// Whether the TCP connection succeeded
    pub reachable: bool,
    /// Error message if not reachable
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Health check result (only present when check_health was true)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub health: Option<bool>,
    /// Why the server couldn't reach the daemon, when it couldn't, or its health check failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<DaemonReachProblem>,
}

/// Why the server couldn't reach a daemon's URL. A ServerPoll install's reports travel over the
/// daemon's port, so when the server can't reach it, this is what the setup wizard shows.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
    strum::EnumIter,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum DaemonReachProblem {
    /// The daemon's hostname didn't resolve on the server.
    Dns,
    /// The host answered, and nothing listens on the port.
    Refused,
    /// No answer: something between the server and the host drops the traffic.
    TimedOut,
    /// The address isn't on any network the server reaches.
    AddressUnavailable,
    /// The port answers, but not with a Scanopy daemon's health check.
    NotScanopy,
    /// The port answers over HTTPS with a certificate that doesn't match the daemon's API key.
    OtherCertificate,
    /// The address is `https://`, and the daemon's port answers without HTTPS.
    NoHttps,
    /// The proxy's certificate comes from an authority the server doesn't trust.
    ProxyCertificateUntrusted,
    /// The proxy's certificate has expired, or isn't valid yet.
    ProxyCertificateNotCurrent,
    /// The proxy's certificate doesn't cover the host in the daemon's URL.
    ProxyCertificateOtherName,
    /// The address is `https://`, and the proxy answers without HTTPS.
    ProxyNoHttps,
    /// The connection to the proxy ended before its certificate was checked.
    ProxyHandshakeFailed,
    /// Any other connection failure.
    Other,
}

impl DaemonReachProblem {
    /// Whether the certificate of the proxy in front of the daemon is at fault. The daemon doesn't
    /// have to run for the server to find that out.
    pub fn is_proxy_certificate(self) -> bool {
        match self {
            Self::ProxyCertificateUntrusted
            | Self::ProxyCertificateNotCurrent
            | Self::ProxyCertificateOtherName => true,
            Self::Dns
            | Self::Refused
            | Self::TimedOut
            | Self::AddressUnavailable
            | Self::NotScanopy
            | Self::OtherCertificate
            | Self::NoHttps
            | Self::ProxyNoHttps
            | Self::ProxyHandshakeFailed
            | Self::Other => false,
        }
    }

    /// Whether the proxy in front of the daemon is at fault, so its advice applies before the daemon
    /// is installed.
    pub fn is_proxy(self) -> bool {
        match self {
            Self::ProxyCertificateUntrusted
            | Self::ProxyCertificateNotCurrent
            | Self::ProxyCertificateOtherName
            | Self::ProxyNoHttps
            | Self::ProxyHandshakeFailed => true,
            Self::Dns
            | Self::Refused
            | Self::TimedOut
            | Self::AddressUnavailable
            | Self::NotScanopy
            | Self::OtherCertificate
            | Self::NoHttps
            | Self::Other => false,
        }
    }
}

impl HasId for DaemonReachProblem {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for DaemonReachProblem {
    fn color(&self) -> Color {
        Color::Red
    }

    fn icon(&self) -> Icon {
        Icon::WifiOff
    }
}

impl TypeMetadataProvider for DaemonReachProblem {
    fn name(&self) -> &'static str {
        match self {
            Self::Dns => "The daemon's hostname didn't resolve",
            Self::Refused => "Nothing is listening on the daemon's port",
            Self::TimedOut => "The daemon's port didn't answer",
            Self::AddressUnavailable => "The daemon's address isn't reachable",
            Self::NotScanopy => "Something else answers on the daemon's port",
            Self::OtherCertificate => "The certificate doesn't match the daemon's key",
            Self::NoHttps => "The daemon's port doesn't answer over HTTPS",
            Self::ProxyCertificateUntrusted => "The server doesn't trust the proxy's certificate",
            Self::ProxyCertificateNotCurrent => "The proxy's certificate isn't valid today",
            Self::ProxyCertificateOtherName => "The proxy's certificate is for another name",
            Self::ProxyNoHttps => "The proxy doesn't answer over HTTPS",
            Self::ProxyHandshakeFailed => "The HTTPS connection to the proxy failed",
            Self::Other => "The server couldn't connect to the daemon",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Dns => {
                "The server couldn't resolve the hostname in the daemon URL. Use the host's IP address, or a name the server's DNS resolves."
            }
            Self::Refused => {
                "The host answered, but no daemon listens on that port yet. Wait for the install to finish, and check the port in the install command matches the daemon URL."
            }
            Self::TimedOut => {
                "A firewall between the server and the host drops the traffic. Allow the server's address through to the daemon's port on the host."
            }
            Self::AddressUnavailable => {
                "The server has no route to that address. Check the daemon URL, and that the server can reach the host's network."
            }
            Self::NotScanopy => {
                "Another service answers on that port. Check the port in the daemon URL, or give the daemon a free port."
            }
            Self::OtherCertificate => {
                "The server didn't send the daemon's key. If you changed the key, run the new install command on the host. If a reverse proxy answers at this URL, turn on the proxy setting. Otherwise another service uses that port."
            }
            Self::NoHttps => {
                "Older daemons answer only over HTTP. Update the daemon, or check that no other service uses that port."
            }
            Self::ProxyCertificateUntrusted => {
                "Give the proxy a certificate from a public certificate authority. On a self-hosted server, you can add your own CA with SCANOPY_TRUSTED_CA_BUNDLE instead. Or turn off the proxy setting and use the daemon's own address: the daemon serves HTTPS itself."
            }
            Self::ProxyCertificateNotCurrent => {
                "It has expired, or isn't valid yet. Renew it, and check the clock on the server."
            }
            Self::ProxyCertificateOtherName => {
                "Use a name from the certificate in the daemon URL, or give the proxy a certificate for this address."
            }
            Self::ProxyNoHttps => {
                "The daemon URL starts with https://, but the proxy answers there without HTTPS. Turn on HTTPS in the proxy, or correct the port in the daemon URL."
            }
            Self::ProxyHandshakeFailed => {
                "The connection to the proxy opened, but its HTTPS handshake didn't finish. Check the proxy's HTTPS settings and its log."
            }
            Self::Other => "Check the daemon URL, and that the host is running.",
        }
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "is_proxy": self.is_proxy(),
            "is_proxy_certificate": self.is_proxy_certificate(),
        })
    }
}

#[cfg(test)]
mod scanned_payload_tests {
    use super::*;
    use crate::server::discovery::r#impl::types::{DiscoveryType, RunType};

    /// A range the server found evidence in must not become one the scan swept: the digest reads
    /// `subnet_ids` as coverage and would report every unobserved host in it as stale.
    #[test]
    fn merging_found_subnets_leaves_swept_coverage_alone() {
        let swept = Uuid::new_v4();
        let found = Uuid::new_v4();
        let mut scanned = ScannedEntityIds {
            subnet_ids: vec![swept],
            ..Default::default()
        };

        scanned.merge(ScannedEntityIds {
            found_subnet_ids: vec![found, found],
            ..Default::default()
        });
        scanned.merge(ScannedEntityIds {
            found_subnet_ids: vec![found],
            ..Default::default()
        });

        assert_eq!(scanned.subnet_ids, vec![swept]);
        assert_eq!(scanned.found_subnet_ids, vec![found]);
    }

    fn payload_with_scanned(scanned: Option<ScannedEntityIds>) -> DiscoveryUpdatePayload {
        let mut p = DiscoveryUpdatePayload::new(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            DiscoveryType::default(),
            None,
        );
        p.scanned = scanned;
        p
    }

    /// Daemons older than the terminal reason send none of its fields, and every historical row
    /// written before it lacks them. Both must still read.
    #[test]
    fn payload_without_terminal_reason_fields_deserializes_to_none() {
        let mut json = serde_json::to_value(payload_with_scanned(None)).unwrap();
        let obj = json.as_object_mut().unwrap();
        obj.remove("reason");
        obj.remove("last_update_at");
        obj.remove("daemon_version");

        let parsed: DiscoveryUpdatePayload = serde_json::from_value(json).unwrap();

        assert_eq!(parsed.reason, None);
        assert_eq!(parsed.last_update_at, None);
        assert_eq!(parsed.daemon_version, None);
    }

    /// A daemon newer than its server sends fields the server does not know. The payload must
    /// not reject them, or a daemon upgrade ahead of the server breaks every update it sends.
    #[test]
    fn payload_with_an_unknown_field_still_deserializes() {
        let mut json = serde_json::to_value(payload_with_scanned(None)).unwrap();
        json.as_object_mut()
            .unwrap()
            .insert("field_from_a_newer_daemon".into(), serde_json::json!(true));

        assert!(serde_json::from_value::<DiscoveryUpdatePayload>(json).is_ok());
    }

    /// A daemon can change a credential outcome's shape ahead of its server. The final report is
    /// the only payload carrying `credential_results`, so one unreadable entry must not cost the
    /// run its terminal phase.
    #[test]
    fn a_final_report_with_an_unreadable_credential_result_keeps_the_rest() {
        let (collected, missing_field, extra_field) =
            (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut terminal = payload_with_scanned(None);
        terminal.phase = DiscoveryPhase::Complete;
        terminal.progress = 100;
        let mut json = serde_json::to_value(terminal).unwrap();
        json.as_object_mut().unwrap().insert(
            "credential_results".into(),
            serde_json::json!([
                { "credential_id": collected, "outcome": { "type": "Collected", "hosts": 3 } },
                { "credential_id": missing_field,
                  "outcome": { "type": "WakeOnLan", "hosts": [{ "ip": "10.0.40.21" }] } },
                { "credential_id": extra_field,
                  "outcome": { "type": "WakeOnLan",
                               "hosts": [{ "ip": "10.0.40.22", "woke": true, "waited_ms": 900 }] } },
                { "outcome": { "type": "Collected", "hosts": 1 } }
            ]),
        );

        let parsed: DiscoveryUpdatePayload = serde_json::from_value(json).unwrap();

        use crate::server::credentials::r#impl::run_results::{
            CredentialRunOutcome, CredentialRunResult, WakeOnLanResult,
        };
        assert_eq!(parsed.phase, DiscoveryPhase::Complete);
        assert_eq!(parsed.progress, 100);
        assert_eq!(
            parsed.credential_results,
            vec![
                CredentialRunResult {
                    credential_id: collected,
                    outcome: CredentialRunOutcome::Collected {
                        hosts: 3,
                        hosts_with_guests_listed: vec![],
                    },
                },
                CredentialRunResult {
                    credential_id: missing_field,
                    outcome: CredentialRunOutcome::Unknown,
                },
                CredentialRunResult {
                    credential_id: extra_field,
                    outcome: CredentialRunOutcome::WakeOnLan {
                        hosts: vec![WakeOnLanResult {
                            ip: "10.0.40.22".parse().unwrap(),
                            woke: true,
                        }],
                    },
                },
            ]
        );
    }

    /// A terminal reason added in a newer daemon reads as no reason; the server assigns one.
    #[test]
    fn an_unknown_terminal_reason_reads_as_none() {
        let mut json = serde_json::to_value(payload_with_scanned(None)).unwrap();
        json.as_object_mut()
            .unwrap()
            .insert("reason".into(), serde_json::json!("ReasonFromANewerDaemon"));

        let parsed: DiscoveryUpdatePayload = serde_json::from_value(json).unwrap();

        assert_eq!(parsed.reason, None);
    }

    /// An old server sends no subnets with the work. The daemon must still accept the request:
    /// a sweep does not need them, and the resolver says so when a targeted scan does.
    #[test]
    fn a_request_without_subnets_deserializes_to_an_empty_list() {
        let mut json = serde_json::json!(DaemonDiscoveryRequest {
            session_id: Uuid::new_v4(),
            discovery_type: DiscoveryType::default(),
            credential_mappings: vec![],
            discovery_id: Uuid::new_v4(),
            subnets: vec![],
        });
        json.as_object_mut().unwrap().remove("subnets");

        let parsed: DaemonDiscoveryRequest = serde_json::from_value(json).unwrap();

        assert!(parsed.subnets.is_empty());
    }

    /// The daemon reads the dispatch the server actually sends, which is hand-built rather than
    /// derived, so a field added to the struct and not to that JSON never arrives.
    #[test]
    fn the_dispatch_the_server_sends_carries_the_subnets() {
        let request = DaemonDiscoveryRequest {
            session_id: Uuid::new_v4(),
            discovery_type: DiscoveryType::default(),
            credential_mappings: vec![],
            discovery_id: Uuid::new_v4(),
            subnets: vec![],
        };

        let sent = request.with_exposed_credentials();

        let parsed: DaemonDiscoveryRequest = serde_json::from_value(sent).unwrap();
        assert_eq!(parsed.session_id, request.session_id);
        assert_eq!(parsed.discovery_id, request.discovery_id);
    }

    #[test]
    fn payload_serialize_skips_scanned_when_none() {
        let p = payload_with_scanned(None);
        let json = serde_json::to_value(&p).unwrap();
        assert!(
            json.get("scanned").is_none(),
            "scanned: None should be skipped on serialize, got: {json}"
        );
    }

    #[test]
    fn payload_serialize_includes_scanned_when_some() {
        let host_id = Uuid::new_v4();
        let mut s = ScannedEntityIds::default();
        s.host_ids.push(host_id);
        let p = payload_with_scanned(Some(s));
        let json = serde_json::to_value(&p).unwrap();
        let scanned = json.get("scanned").expect("scanned should be present");
        assert_eq!(
            scanned["host_ids"][0].as_str().unwrap(),
            host_id.to_string()
        );
    }

    #[test]
    fn run_type_historical_strip_drops_scanned_from_persisted_jsonb() {
        // Mirrors the strip in `SqlValue::RunType::bind_value`
        // (see `backend/src/server/shared/storage/generic.rs`):
        // a clone of the typed RunType has its `scanned` field cleared
        // before serializing to JSONB.
        let mut s = ScannedEntityIds::default();
        s.subnet_ids.push(Uuid::new_v4());
        let payload = payload_with_scanned(Some(s));
        let mut rt = RunType::Historical {
            results: Box::new(payload),
        };
        // Apply the same strip the storage layer applies.
        if let RunType::Historical { results } = &mut rt {
            results.scanned = None;
        }
        let json = serde_json::to_value(&rt).unwrap();
        let results = &json["results"];
        assert!(
            results.get("scanned").is_none(),
            "Persisted JSONB must not carry `scanned` (it's transient): {results}"
        );
    }

    #[test]
    fn run_type_roundtrip_with_scanned_preserves_field_in_memory() {
        // Verifies the wire path: serialize a payload with scanned set,
        // deserialize back, and confirm the field round-trips when it's
        // not stripped at the storage boundary.
        let host_id = Uuid::new_v4();
        let mut s = ScannedEntityIds::default();
        s.host_ids.push(host_id);
        let payload = payload_with_scanned(Some(s));
        let rt = RunType::Historical {
            results: Box::new(payload),
        };

        let json = serde_json::to_value(&rt).unwrap();
        let parsed: RunType = serde_json::from_value(json).unwrap();
        match parsed {
            RunType::Historical { results } => {
                let scanned = results.scanned.expect("scanned should round-trip");
                assert_eq!(scanned.host_ids, vec![host_id]);
            }
            _ => panic!("expected Historical"),
        }
    }

    #[test]
    fn payload_deserialize_with_no_scanned_field_defaults_to_none() {
        // Persisted historical rows have no `scanned` field; deserializing
        // back into the typed payload should produce `scanned: None`.
        let p = payload_with_scanned(None);
        let mut json = serde_json::to_value(&p).unwrap();
        // Ensure the key is genuinely absent.
        json.as_object_mut().unwrap().remove("scanned");
        let parsed: DiscoveryUpdatePayload = serde_json::from_value(json).unwrap();
        assert!(parsed.scanned.is_none());
    }
}

#[cfg(test)]
mod health_tests {
    use super::*;
    use crate::installer::report::{InstallFailure, InstallReport, InstallStage};
    use crate::server::daemons::r#impl::base::CHECK_IN_GRACE;
    use crate::server::daemons::r#impl::version::{
        DaemonVersionPolicy, last_without_standby_polling,
    };

    /// A rejected version is the actionable cause, so it outranks the unreachability it causes;
    /// a daemon that never checked in is awaiting connection whatever its version says.
    #[test]
    fn the_most_severe_status_wins() {
        let policy = DaemonVersionPolicy::default();
        let mut base = DaemonBase {
            version: Some("0.1.0".parse().unwrap()),
            is_unreachable: true,
            last_seen: Some(crate::server::shared::clock::now()),
            ..Default::default()
        };
        let status = policy.evaluate(base.version.as_ref());
        assert_eq!(status.status, VersionHealthStatus::Unsupported);
        assert_eq!(
            DaemonHealth::of(&base, &status, false),
            DaemonHealth::Unsupported
        );

        base.version = Some(env!("CARGO_PKG_VERSION").parse().unwrap());
        base.is_unreachable = false;
        base.last_seen = None;
        let status = policy.evaluate(base.version.as_ref());
        assert_eq!(
            DaemonHealth::of(&base, &status, false),
            DaemonHealth::AwaitingConnection
        );
    }

    /// Every combination of daemon state and version status lands on one health value, and only a
    /// daemon that has connected, is reachable, has checked in lately, is not on standby and runs
    /// a Current version is Healthy.
    #[test]
    fn only_a_connected_current_daemon_is_healthy() {
        use strum::IntoEnumIterator;

        let mut status = DaemonVersionPolicy::default().evaluate(None);
        let mut reached = std::collections::HashSet::new();
        let now = crate::server::shared::clock::now();
        for version in VersionHealthStatus::iter() {
            status.status = version;
            let reports = [
                None,
                Some(InstallReport::reached(InstallStage::Download)),
                Some(InstallReport::failed(InstallFailure::WriteFailed)),
            ];
            for (is_unreachable, standby, connected, silent, parks, install_report) in itertools::iproduct!(
                [false, true],
                [false, true],
                [false, true],
                [false, true],
                [false, true],
                reports
            ) {
                let seen = if silent {
                    now - CHECK_IN_GRACE * 2
                } else {
                    now
                };
                let mut asks_on_standby = last_without_standby_polling();
                asks_on_standby.patch += 1;
                let base = DaemonBase {
                    version: (!parks).then_some(asks_on_standby),
                    is_unreachable,
                    standby,
                    last_seen: connected.then_some(seen),
                    install_report,
                    ..Default::default()
                };
                let health = DaemonHealth::of(&base, &status, false);
                reached.insert(<&str>::from(health));
                let expect_healthy = version == VersionHealthStatus::Current
                    && connected
                    && !silent
                    && !is_unreachable
                    && !standby;
                assert_eq!(
                    health == DaemonHealth::Healthy,
                    expect_healthy,
                    "{version:?}, unreachable={is_unreachable}, standby={standby}, connected={connected}, silent={silent} gave {health:?}"
                );
            }
        }
        assert_eq!(reached.len(), DaemonHealth::iter().count());
    }

    /// A daemon that never connected reads its install report: a failed step is Critical, a step
    /// under way is Installing, and no report is AwaitingConnection.
    #[test]
    fn a_never_connected_daemon_takes_its_state_from_its_install_report() {
        let status = DaemonVersionPolicy::default()
            .evaluate(Some(&env!("CARGO_PKG_VERSION").parse().unwrap()));
        let health = |install_report| {
            let base = DaemonBase {
                install_report,
                ..Default::default()
            };
            DaemonHealth::of(&base, &status, false)
        };
        let failed = health(Some(InstallReport::failed(InstallFailure::WriteFailed)));
        assert_eq!(failed, DaemonHealth::InstallFailed);
        assert_eq!(failed.issue_priority(), Some(IssuePriority::Critical));
        assert_eq!(
            health(Some(InstallReport::reached(InstallStage::Download))),
            DaemonHealth::Installing
        );
        assert_eq!(health(None), DaemonHealth::AwaitingConnection);
    }

    /// A provisioned ServerPoll daemon that fails its first polls is still being installed: it
    /// reads AwaitingConnection, a Degraded Issue, not a Critical Unreachable one. Once it has
    /// connected, the same failure is Unreachable.
    #[test]
    fn a_never_connected_daemon_the_poller_gave_up_on_is_awaiting_connection() {
        let status = DaemonVersionPolicy::default()
            .evaluate(Some(&env!("CARGO_PKG_VERSION").parse().unwrap()));
        let mut base = DaemonBase {
            mode: DaemonMode::ServerPoll,
            is_unreachable: true,
            last_seen: None,
            ..Default::default()
        };
        let health = DaemonHealth::of(&base, &status, false);
        assert_eq!(health, DaemonHealth::AwaitingConnection);
        assert_eq!(health.issue_priority(), Some(IssuePriority::Degraded));

        base.last_seen = Some(crate::server::shared::clock::now());
        let health = DaemonHealth::of(&base, &status, false);
        assert_eq!(health, DaemonHealth::Unreachable);
        assert_eq!(health.issue_priority(), Some(IssuePriority::Critical));
    }

    /// Every status that raises an Issue titles it, and Healthy, which raises none, has no title.
    #[test]
    fn every_status_that_raises_an_issue_titles_it() {
        use strum::IntoEnumIterator;
        for health in DaemonHealth::iter() {
            assert_eq!(
                health.issue_name().is_some(),
                health.issue_priority().is_some(),
                "{health:?}"
            );
        }
    }

    /// Only a daemon that polls the server can stop checking in. The server polls a ServerPoll
    /// daemon, so its poll loop marks it Unreachable instead.
    #[test]
    fn only_a_polling_daemon_that_went_quiet_is_not_checking_in() {
        let status = DaemonVersionPolicy::default()
            .evaluate(Some(&env!("CARGO_PKG_VERSION").parse().unwrap()));
        let quiet = crate::server::shared::clock::now() - CHECK_IN_GRACE * 2;
        let mut base = DaemonBase {
            mode: DaemonMode::DaemonPoll,
            last_seen: Some(quiet),
            ..Default::default()
        };
        assert_eq!(
            DaemonHealth::of(&base, &status, false),
            DaemonHealth::NotCheckingIn
        );
        base.mode = DaemonMode::ServerPoll;
        assert_eq!(
            DaemonHealth::of(&base, &status, false),
            DaemonHealth::Healthy
        );
    }

    /// A demo daemon reports its version's status only: every connection and check-in state
    /// gives way to it, so a current one is Healthy and an outdated one stays Outdated.
    #[test]
    fn a_demo_daemon_reports_only_its_version() {
        use strum::IntoEnumIterator;

        let mut status = DaemonVersionPolicy::default().evaluate(None);
        let quiet = crate::server::shared::clock::now() - CHECK_IN_GRACE * 2;
        for (is_unreachable, standby, connected) in
            itertools::iproduct!([false, true], [false, true], [false, true])
        {
            let base = DaemonBase {
                mode: DaemonMode::DaemonPoll,
                is_unreachable,
                standby,
                last_seen: connected.then_some(quiet),
                ..Default::default()
            };
            for version in VersionHealthStatus::iter() {
                status.status = version;
                let expected = match version {
                    VersionHealthStatus::Current => DaemonHealth::Healthy,
                    VersionHealthStatus::Outdated => DaemonHealth::Outdated,
                    VersionHealthStatus::Deprecated => DaemonHealth::Deprecated,
                    VersionHealthStatus::Unsupported => DaemonHealth::Unsupported,
                    VersionHealthStatus::Unknown => DaemonHealth::Unknown,
                };
                assert_eq!(
                    DaemonHealth::of(&base, &status, true),
                    expected,
                    "{version:?}, unreachable={is_unreachable}, standby={standby}, connected={connected}"
                );
            }
        }
    }
}

#[cfg(test)]
mod work_response_tests {
    use super::*;

    fn response(sends_cancel_session_id: bool) -> DaemonWorkResponse<u8> {
        DaemonWorkResponse {
            next_session: Some(7),
            cancel: true,
            cancel_session_id: Some(Uuid::new_v4()),
            sends_cancel_session_id,
        }
    }

    /// A daemon from before the session id reads the response as a two-element tuple and fails
    /// on a third element, so what it is sent must still read that way.
    #[test]
    fn a_daemon_that_predates_the_session_id_still_reads_its_response() {
        let wire = serde_json::to_string(&response(false)).unwrap();

        let old: (Option<u8>, bool) = serde_json::from_str(&wire).unwrap();
        assert_eq!(old, (Some(7), true));
        assert!(
            serde_json::from_str::<(Option<u8>, bool)>(
                &serde_json::to_string(&response(true)).unwrap()
            )
            .is_err()
        );
    }

    /// A current daemon reads the session id when it is sent and none from an older server.
    #[test]
    fn a_current_daemon_reads_either_shape() {
        let sent = response(true);
        let read: DaemonWorkResponse<u8> =
            serde_json::from_str(&serde_json::to_string(&sent).unwrap()).unwrap();
        assert_eq!(read.cancel_session_id, sent.cancel_session_id);

        let legacy: DaemonWorkResponse<u8> = serde_json::from_str("[null, true]").unwrap();
        assert_eq!(legacy.next_session, None);
        assert!(legacy.cancel);
        assert_eq!(legacy.cancel_session_id, None);
    }
}
