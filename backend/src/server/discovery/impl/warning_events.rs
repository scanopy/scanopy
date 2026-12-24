//! The event a discovery warning is, once it reaches the server.
//!
//! Warnings arrive from two producers that cannot share a carrier any other way: the daemon posts
//! them on the terminal payload, and LLDP/CDP resolution appends its own *after* that payload has
//! been written and its `DiscoveryPhase` event published. Hanging codes off `DiscoveryScope` would
//! therefore have counted the first producer and silently missed the second — and it would have
//! put a payload list on an identity scope.
//!
//! So the warning is its own operation, published once per occurrence by both producers, and the
//! metrics, analytics and logging subscribers each read it once. That is a fold rather than a
//! chain: nothing here republishes a fact to inform some other operation's subscriber.
//!
//! The code *is* the operation, which is what lets a subscriber filter by code, the metric label by
//! it directly, and the log line name itself after it.

use std::borrow::Cow;
use std::collections::HashSet;

use semver::Version;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::daemon::discovery::types::warnings::metadata::Severity;
use crate::daemon::discovery::types::warnings::{DiscoveryWarning, DiscoveryWarningCode};
use crate::server::credentials::r#impl::mapping::CredentialQueryPayloadDiscriminants;
use crate::server::daemons::r#impl::base::DaemonOs;
use crate::server::shared::events::EventFlags;
use crate::server::shared::events::traits::{
    EventFilter, EventScope, Operation, ScopeOrganization,
};
use crate::server::shared::events::types::EventLogLevel;

/// Which run a warning came from, and which integration produced it.
///
/// `integration` is on the scope rather than in the operation because it is an identity dimension:
/// it is the metric's second label, and the bus's whole shape puts those on the scope. `warning`
/// rides along so the log line carries the occurrence's own evidence — the address, the counts, the
/// library's diagnostic — which is the thing that used to exist only in a `tracing::warn!` the
/// operator could not read.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct DiscoveryWarningScope {
    pub site_id: Uuid,
    pub session_id: Uuid,
    pub daemon_id: Uuid,
    /// The daemon's version and OS when the session finished. `None` when the daemon is gone or
    /// never reported them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daemon_version: Option<Version>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daemon_os: Option<DaemonOs>,
    /// `None` for the scan-level and link-resolution findings, which belong to the pipeline rather
    /// than to any one integration. It becomes the metric's `none` label rather than being dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration: Option<CredentialQueryPayloadDiscriminants>,
    pub warning: DiscoveryWarning,
    /// Whether an earlier run on this site already reported this unconfirmed host. Every run
    /// reports a host until a person confirms it, so the metric counts only the first report.
    #[serde(default)]
    pub unconfirmed_host_reported_before: bool,
}

impl EventScope for DiscoveryWarningScope {
    fn organization(&self) -> Option<ScopeOrganization> {
        Some(ScopeOrganization::Site(self.site_id))
    }
}

/// What leaves the server about a warning: which run, which failure mode, whose integration.
/// Nothing that identifies a customer's network: no address, no host id, and not the library
/// diagnostic on `detail`.
#[derive(crate::server::shared::telemetry::TelemetrySafe, Serialize)]
struct DiscoveryWarningMetadata<'a> {
    session_id: Uuid,
    site_id: Uuid,
    daemon_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    daemon_version: Option<&'a Version>,
    #[serde(skip_serializing_if = "Option::is_none")]
    daemon_os: Option<DaemonOs>,
    code: DiscoveryWarningCode,
    /// `"none"` for scan-level findings, matching the metric label.
    integration: &'static str,
}

impl Operation for DiscoveryWarningCode {
    type Scope = DiscoveryWarningScope;
    type Flags = EventFlags;
    type Filter = EventFilter<DiscoveryWarningCode>;

    /// From the warning's severity, the same one its icon shows: data the scan lost or got only
    /// in part warns, and a fact about the device that needs no fix is info. None is an error: a
    /// fatal finding sets `error` on the payload and fails the run instead.
    fn log_level(&self) -> EventLogLevel {
        match self.severity() {
            Severity::Lost | Severity::Degraded => EventLogLevel::Warn,
            Severity::Informational => EventLogLevel::Info,
        }
    }

    fn event_name(&self, _scope: &DiscoveryWarningScope) -> Cow<'static, str> {
        "discovery_warning".into()
    }

    /// The code, so the log line names the failure mode itself.
    fn log_label(&self, _scope: &DiscoveryWarningScope) -> String {
        self.to_string()
    }

    fn metadata<'a>(
        &'a self,
        scope: &'a DiscoveryWarningScope,
        _flags: &'a Self::Flags,
    ) -> impl crate::server::shared::telemetry::TelemetrySafe + Send + 'a {
        DiscoveryWarningMetadata {
            session_id: scope.session_id,
            site_id: scope.site_id,
            daemon_id: scope.daemon_id,
            daemon_version: scope.daemon_version.as_ref(),
            daemon_os: scope.daemon_os,
            code: *self,
            integration: scope.integration.map_or("none", Into::into),
        }
    }
}

impl DiscoveryWarningScope {
    /// The scope for one warning from one session, reported by `daemon`.
    /// `unconfirmed_hosts_reported` is the hosts earlier runs on the site reported as unconfirmed.
    pub fn new(
        site_id: Uuid,
        session_id: Uuid,
        daemon: &WarningDaemon,
        warning: DiscoveryWarning,
        unconfirmed_hosts_reported: &HashSet<Uuid>,
    ) -> Self {
        Self {
            site_id,
            session_id,
            daemon_id: daemon.id,
            daemon_version: daemon.version.clone(),
            daemon_os: daemon.os,
            integration: warning.integration(),
            unconfirmed_host_reported_before: warning
                .unconfirmed_host_id()
                .is_some_and(|host_id| unconfirmed_hosts_reported.contains(&host_id)),
            warning,
        }
    }
}

/// The daemon a session's warnings came from, as the warning events name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarningDaemon {
    pub id: Uuid,
    pub version: Option<Version>,
    pub os: Option<DaemonOs>,
}
