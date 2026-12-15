//! Each Issue type's condition, in one exhaustive match over facts gathered once.
//!
//! [`IssueDiscriminants::items`] is pure: [`IssueContext`] is a plain struct
//! [`super::service::IssueService::gather`] fills through each entity's service, so every arm is
//! tested from a hand-built context.

mod account;
mod daemon_host;
mod scans;
mod server;
#[cfg(test)]
mod tests;

pub use account::{BillingFacts, CloudLicenseFacts, IssueServer, LicenseFacts};
pub use daemon_host::DaemonHostCredential;
use daemon_host::{covered_by_daemon_host_item, unanswered_daemon_host_items};
pub use scans::is_issue_warning;
use scans::{failed_scan_items, run_warning_items};
pub use server::{ServerFacts, ServerState};

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use semver::Version;
use uuid::Uuid;

use super::types::{FailedScan, Issue, IssueDiscriminants};
use crate::{
    daemon::discovery::types::{
        base::DiscoveryTerminalReason,
        warnings::{DiscoveryWarning, DiscoveryWarningCode},
    },
    server::{
        auth::access::Resource,
        credentials::r#impl::types::CredentialIntegration,
        daemons::r#impl::{api::DaemonHealth, version::applicable_sunset},
        github::latest_release::AvailableUpgrade,
    },
};

/// A daemon as the Issues list reads it.
#[derive(Debug, Clone)]
pub struct IssueDaemon {
    pub id: Uuid,
    pub name: String,
    pub site_id: Uuid,
    pub health: DaemonHealth,
    pub version: Option<Version>,
}

#[derive(Debug, Clone)]
pub struct IssueSite {
    pub id: Uuid,
    pub name: String,
}

/// A credential no scan will send to a daemon.
#[derive(Debug, Clone)]
pub struct TargetlessCredential {
    pub id: Uuid,
    pub name: String,
    pub integration: CredentialIntegration,
}

/// An integration the latest scans found on hosts with no credential of it, still uncovered now.
#[derive(Debug, Clone)]
pub struct UncoveredIntegration {
    pub integration: CredentialIntegration,
    pub host_ids: Vec<Uuid>,
    pub site_ids: Vec<Uuid>,
}

/// One of the runs the Issues list reads for a daemon, holding only the Issue warnings it reads: a
/// latest completed run, or a failed run since one, which carries its credential warnings.
#[derive(Debug, Clone)]
pub struct DaemonRunWarnings {
    pub daemon_id: Uuid,
    pub discovery_id: Uuid,
    /// The scan the run belongs to, whose settings answer some warnings.
    pub scan_id: Option<Uuid>,
    pub warnings: Vec<DiscoveryWarning>,
}

/// A scan whose latest run didn't finish.
#[derive(Debug, Clone)]
pub struct FailedScanRun {
    pub daemon_id: Uuid,
    pub scan_id: Uuid,
    pub scan_name: String,
    /// The latest run, which didn't finish.
    pub run_id: Uuid,
    pub reason: DiscoveryTerminalReason,
    /// The error the run ended with, if it has one.
    pub error: Option<String>,
    /// The run before it didn't finish either.
    pub previous_run_failed: bool,
    /// An enabled schedule runs the scan again.
    pub scheduled: bool,
    /// The scan's next run is a full scan: this run was one, and didn't count.
    pub next_run_full: bool,
}

/// The facts every Issue type's condition reads.
#[derive(Debug, Clone)]
pub struct IssueContext {
    /// The org's daemons, oldest first.
    pub daemons: Vec<IssueDaemon>,
    pub sites: Vec<IssueSite>,
    pub targetless_credentials: Vec<TargetlessCredential>,
    pub uncovered_integrations: Vec<UncoveredIntegration>,
    /// Credentials assigned to a daemon's own host, once per daemon host.
    pub daemon_host_credentials: Vec<DaemonHostCredential>,
    /// Each daemon's latest run of each discovery type, newest first.
    pub run_warnings: Vec<DaemonRunWarnings>,
    /// Each daemon's scans whose latest run didn't finish, newest first.
    pub failed_scans: Vec<FailedScanRun>,
    /// Unconfirmed hosts per site, on the sites the user reads hosts on. Sites with none are absent.
    pub unconfirmed_hosts: Vec<(Uuid, u64)>,
    /// Unconfirmed subnets per site, on the sites the user reads subnets on.
    pub unconfirmed_subnets: Vec<(Uuid, u64)>,
    /// The names of the hosts and credentials the Issues name, which their chips show.
    pub subject_names: crate::server::issues::types::SubjectNames,
    /// Whether the org has recorded the InstallDaemon Setup step: its first daemon connected.
    /// Before then the step already asks for a daemon, so no site is reported without one, and
    /// the step shows the first daemon's state in place of its DaemonHealth Issue.
    pub install_daemon_recorded: bool,
    /// The resources the user may write. `None` in the sweep, which acts for the whole org and
    /// passes every write check.
    pub can_write: Option<BTreeSet<Resource>>,
    /// The org's billing.
    pub billing: BillingFacts,
    /// The server's license. `None` on a server with no license key, and in the sweep.
    pub license: Option<LicenseFacts>,
    /// A newer release than this server's. `None` on Scanopy Cloud, when the update check is off
    /// or hasn't answered, and in the sweep.
    pub available_upgrade: Option<AvailableUpgrade>,
    /// The self-hosted server's settings. `None` on Scanopy Cloud, and in the sweep.
    pub server: Option<ServerFacts>,
    /// A license-plan org's own server, as Scanopy Cloud sees it. `None` everywhere else.
    pub cloud_license: Option<CloudLicenseFacts>,
    /// When the facts were read.
    pub now: DateTime<Utc>,
}

impl IssueContext {
    /// The facts of an org whose Issues are its account's only, its billing and what Scanopy Cloud
    /// sees of its server: a license-plan org on Scanopy Cloud, whose network lives on its own
    /// server.
    pub fn account_only(
        billing: BillingFacts,
        cloud_license: CloudLicenseFacts,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            daemons: Vec::new(),
            sites: Vec::new(),
            targetless_credentials: Vec::new(),
            uncovered_integrations: Vec::new(),
            daemon_host_credentials: Vec::new(),
            run_warnings: Vec::new(),
            failed_scans: Vec::new(),
            unconfirmed_hosts: Vec::new(),
            unconfirmed_subnets: Vec::new(),
            subject_names: Default::default(),
            install_daemon_recorded: false,
            can_write: None,
            billing,
            license: None,
            available_upgrade: None,
            server: None,
            cloud_license: Some(cloud_license),
            now,
        }
    }

    fn can_write(&self, resource: Resource) -> bool {
        self.can_write
            .as_ref()
            .is_none_or(|writable| writable.contains(&resource))
    }
}

impl IssueDiscriminants {
    /// This type's Issues for the org, one per affected entity.
    pub fn items(self, ctx: &IssueContext) -> Vec<Issue> {
        use IssueDiscriminants as T;
        match self {
            // The org's first daemon, before any has connected, shows its state on the
            // InstallDaemon Setup step instead.
            T::DaemonHealth => {
                let pending = DaemonHealth::pending_first_daemon(
                    ctx.install_daemon_recorded,
                    ctx.daemons.iter().map(|d| (d.id, d.health)),
                );
                ctx.daemons
                    .iter()
                    .filter(|d| d.health != DaemonHealth::Healthy && pending != Some(d.id))
                    .map(|d| Issue::DaemonHealth {
                        daemon_id: d.id,
                        name: d.name.clone(),
                        site_id: d.site_id,
                        health: d.health,
                        sunset: (d.health == DaemonHealth::Deprecated)
                            .then(|| applicable_sunset(d.version.as_ref()))
                            .flatten()
                            .map(|(_, sunset)| sunset),
                    })
                    .collect()
            }
            T::UncoveredIntegration => ctx
                .uncovered_integrations
                .iter()
                .map(|u| Issue::UncoveredIntegration {
                    integration: u.integration,
                    host_ids: u.host_ids.clone(),
                    site_ids: u.site_ids.clone(),
                })
                .collect(),
            T::TargetlessCredential => ctx
                .targetless_credentials
                .iter()
                .map(|c| Issue::TargetlessCredential {
                    credential_id: c.id,
                    name: c.name.clone(),
                    integration: c.integration,
                })
                .collect(),
            T::CredentialUnansweredOnDaemonHost => unanswered_daemon_host_items(ctx),
            // Before the first connection, the InstallDaemon step already asks for a daemon.
            T::SiteWithoutDaemon if !ctx.install_daemon_recorded => Vec::new(),
            T::SiteWithoutDaemon => ctx
                .sites
                .iter()
                .filter(|s| !ctx.daemons.iter().any(|d| d.site_id == s.id))
                .map(|s| Issue::SiteWithoutDaemon {
                    site_id: s.id,
                    name: s.name.clone(),
                })
                .collect(),
            T::RunWarnings => run_warning_items(ctx),
            T::FailedScans => failed_scan_items(ctx),
            T::UnconfirmedHosts if ctx.can_write(Resource::Host) => ctx
                .unconfirmed_hosts
                .iter()
                .filter(|(_, count)| *count > 0)
                .map(|&(site_id, count)| Issue::UnconfirmedHosts { site_id, count })
                .collect(),
            T::UnconfirmedSubnets if ctx.can_write(Resource::Subnet) => ctx
                .unconfirmed_subnets
                .iter()
                .filter(|(_, count)| *count > 0)
                .map(|&(site_id, count)| Issue::UnconfirmedSubnets { site_id, count })
                .collect(),
            T::UnconfirmedHosts | T::UnconfirmedSubnets => Vec::new(),
            T::MissingPaymentMethod => account::missing_payment_items(ctx),
            T::TrialEndingWithoutPayment => account::trial_ending_items(ctx),
            T::TrialEndingWithQuote => account::trial_ending_with_quote_items(ctx),
            T::BillingPastDue => account::past_due_items(ctx),
            T::LicenseExpiring => account::license_expiring_items(ctx),
            T::LicenseInstanceLimit => account::instance_limit_items(ctx),
            T::ServerHealth => account::server_health_items(ctx),
            T::AirGappedKeyExpiring => account::airgap_expiring_items(ctx),
            T::AirGappedRenewalInvoice => account::airgap_renewal_invoice_items(ctx),
            T::UpgradeAvailable => account::upgrade_items(ctx),
            T::EmailDeliveryFailing => server::email_items(ctx),
            T::PublicUrlNotSet => server::public_url_items(ctx),
            T::DefaultDatabasePassword => server::database_password_items(ctx),
            T::InsecureSessionCookies => server::session_cookie_items(ctx),
            T::ClientIpSourceNotSet => server::client_ip_items(ctx),
        }
    }
}
