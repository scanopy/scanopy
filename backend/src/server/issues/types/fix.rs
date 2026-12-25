//! What clears an Issue: the action the user takes, with its button label, and the docs section
//! beside it. Every Issue type names one ([`IssueDiscriminants::fix`]), so a new
//! type doesn't compile until it says how it is cleared.

use super::*;
use crate::installer::{checks::TroubleshootingCheck, report::InstallTarget};

/// What the user does to clear an Issue. The Issue row carries the ids the action needs (the
/// daemon to open, the hosts to pre-assign), so an action holds only what the row doesn't.
#[derive(Serialize, ToSchema, Clone, Debug, PartialEq, Eq, EnumDiscriminants)]
#[strum_discriminants(derive(Serialize, IntoStaticStr, EnumIter, Hash))]
#[serde(tag = "type")]
pub enum IssueAction {
    /// Open the daemon's page.
    #[schema(title = "OpenDaemon")]
    OpenDaemon,
    /// Open the licensed server on the Servers tab: its install stages, status and settings.
    #[schema(title = "OpenServer")]
    OpenServer,
    /// Check that the daemon runs and reaches the server, with the connection help.
    #[schema(title = "TroubleshootConnection")]
    TroubleshootConnection,
    /// Install the current release on the daemon's machine.
    #[schema(title = "UpgradeDaemon")]
    UpgradeDaemon,
    /// Upgrade the daemon before its release's sunset date.
    #[schema(title = "UpgradeDaemonBeforeSunset")]
    UpgradeDaemonBeforeSunset,
    /// Run one of the daemon's scans, which takes it off standby.
    #[schema(title = "WakeDaemon")]
    WakeDaemon,
    /// Install a daemon on the Issue's site.
    #[schema(title = "InstallDaemonOnSite")]
    InstallDaemonOnSite,
    /// Create a credential for the integration, pre-assigned to the Issue's hosts or sites.
    #[schema(title = "CreateCredential")]
    CreateCredential,
    /// Give the credential a site, host or discovery to be sent to.
    #[schema(title = "AssignCredentialTargets")]
    AssignCredentialTargets,
    /// Move the credential off the daemon's own host, onto the hosts that run the integration.
    #[schema(title = "ReassignCredential")]
    ReassignCredential,
    /// Open the scan run that raised the warning, whose report says what to check on the device.
    #[schema(title = "TroubleshootDevice")]
    TroubleshootDevice,
    /// Open the scan run that raised the warning.
    #[schema(title = "OpenScanRun")]
    OpenScanRun,
    /// Resolve the address range a scan assumed.
    #[schema(title = "ResolveAssumedRange")]
    ResolveAssumedRange,
    /// Confirm or dismiss the host only another device reported.
    #[schema(title = "ResolveUnconfirmedHost")]
    ResolveUnconfirmedHost,
    /// Merge the host records a neighbour's identifier matched.
    #[schema(title = "MergeDuplicateHosts")]
    MergeDuplicateHosts,
    /// Install a daemon on the hypervisor its guests sit behind.
    #[schema(title = "InstallDaemonOnHypervisor")]
    InstallDaemonOnHypervisor,
    /// Install a daemon on a guest attached to the isolated bridge.
    #[schema(title = "InstallDaemonOnBridge")]
    InstallDaemonOnBridge,
    /// Install the daemon on the machine itself, outside the desktop VM.
    #[schema(title = "InstallDaemonOnHost")]
    InstallDaemonOnHost,
    /// Install a daemon with an interface on the subnet.
    #[schema(title = "InstallDaemonOnSubnet")]
    InstallDaemonOnSubnet,
    /// Lower ARP Scan Cutoff on the scan's Performance tab.
    #[schema(title = "LowerArpCutoff")]
    LowerArpCutoff,
    /// Add the guests' subnet to the scan's targets.
    #[schema(title = "AddSubnetToScan")]
    AddSubnetToScan,
    /// Narrow the scan's target to the part that holds hosts.
    #[schema(title = "NarrowScan")]
    NarrowScan,
    /// Remove the subnet from the scan's targets.
    #[schema(title = "RemoveSubnetFromScan")]
    RemoveSubnetFromScan,
    /// A fault in Scanopy with no setting to change: report it.
    #[schema(title = "ReportBug")]
    ReportBug,
    /// Raise the daemon's file-descriptor limit, with the guide.
    #[schema(title = "RaiseFdLimit")]
    RaiseFdLimit,
    /// Change the daemon's own configuration, with the reference.
    #[schema(title = "OpenDaemonConfigGuide")]
    OpenDaemonConfigGuide,
    /// Point the credential at a host the scan reaches.
    #[schema(title = "ChangeCredentialTarget")]
    ChangeCredentialTarget,
    /// Check the address the credential targets.
    #[schema(title = "CheckCredentialTarget")]
    CheckCredentialTarget,
    /// Check the address and port on the credential.
    #[schema(title = "CheckCredentialAddress")]
    CheckCredentialAddress,
    /// Check the port configured on the credential.
    #[schema(title = "CheckCredentialPort")]
    CheckCredentialPort,
    /// Update the credential's username, password or community string.
    #[schema(title = "UpdateCredentialSecret")]
    UpdateCredentialSecret,
    /// Enter the credential again.
    #[schema(title = "ReenterCredential")]
    ReenterCredential,
    /// Set the daemon OS the credential reads files on.
    #[schema(title = "SetCredentialDaemonOs")]
    SetCredentialDaemonOs,
    /// Choose the SSH login the credential runs over.
    #[schema(title = "ChooseSshLogin")]
    ChooseSshLogin,
    /// Check the SNMP credential the device answered.
    #[schema(title = "CheckSnmpCredential")]
    CheckSnmpCredential,
    /// Open the credential, whose fix only the warning's detail names.
    #[schema(title = "OpenCredential")]
    OpenCredential,
    /// Open the switch port a person set a connected device on.
    #[schema(title = "OpenConnectedPort")]
    OpenConnectedPort,
    /// Run the scans again. Only a run that finishes clears a failed scan.
    #[schema(title = "RetryScan")]
    RetryScan,
    /// Move the scan's schedule off another scan's on the same daemon.
    #[schema(title = "RescheduleScan")]
    RescheduleScan,
    /// Give the scan more time, or split its subnets across daemons.
    #[schema(title = "RaiseMaxDuration")]
    RaiseMaxDuration,
    /// Open the site's hosts that only other devices reported.
    #[schema(title = "ReviewUnconfirmedHosts")]
    ReviewUnconfirmedHosts,
    /// Open the site's subnets that only other devices reported.
    #[schema(title = "ReviewUnconfirmedSubnets")]
    ReviewUnconfirmedSubnets,
    /// Open the payment method dialog.
    #[schema(title = "AddPaymentMethod")]
    AddPaymentMethod,
    /// Open Settings, Billing, to update the payment method.
    #[schema(title = "OpenBilling")]
    OpenBilling,
    /// Renew the license under License in Scanopy Cloud.
    #[schema(title = "RenewLicense")]
    RenewLicense,
    /// Delete retired servers under License in Scanopy Cloud, or mark test servers non-production.
    #[schema(title = "ManageLicenseServers")]
    ManageLicenseServers,
    /// Find why the server stopped checking in, with the checklist from the server setup wizard.
    #[schema(title = "TroubleshootLicenseCheckIn")]
    TroubleshootLicenseCheckIn,
    /// Download the renewed air-gapped key under License in Scanopy Cloud, to set on the server.
    #[schema(title = "DownloadLicenseKey")]
    DownloadLicenseKey,
    /// Upgrade this server to the latest release.
    #[schema(title = "UpgradeServer")]
    UpgradeServer,
    /// Set environment variables on the server, then restart it.
    #[schema(title = "SetServerEnv")]
    SetServerEnv {
        /// The variables to set.
        #[schema(value_type = Vec<String>)]
        vars: Vec<&'static str>,
    },
}

/// Who carries out a fix when an AI agent works through the Issues.
#[derive(Serialize, Deserialize, ToSchema, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum FixedBy {
    /// The agent, with a change in Scanopy.
    AgentInScanopy,
    /// The agent, on the daemon's or server's host.
    AgentOnHost,
    /// The agent, once the user has answered what only they know.
    AgentAfterAnswer,
    /// The user, on the screen the Issue links to.
    User,
}

impl IssueAction {
    /// The checks that find the cause on the host.
    pub fn checks(&self) -> Vec<TroubleshootingCheck> {
        let target = match self {
            Self::OpenDaemon | Self::TroubleshootConnection => InstallTarget::Daemon,
            Self::OpenServer | Self::TroubleshootLicenseCheckIn => InstallTarget::Server,
            Self::WakeDaemon
            | Self::RetryScan
            | Self::RescheduleScan
            | Self::RaiseMaxDuration
            | Self::LowerArpCutoff
            | Self::AddSubnetToScan
            | Self::NarrowScan
            | Self::RemoveSubnetFromScan
            | Self::CreateCredential
            | Self::AssignCredentialTargets
            | Self::ReassignCredential
            | Self::ChangeCredentialTarget
            | Self::CheckCredentialTarget
            | Self::CheckCredentialAddress
            | Self::CheckCredentialPort
            | Self::SetCredentialDaemonOs
            | Self::UpgradeDaemon
            | Self::UpgradeDaemonBeforeSunset
            | Self::InstallDaemonOnSite
            | Self::InstallDaemonOnHypervisor
            | Self::InstallDaemonOnBridge
            | Self::InstallDaemonOnHost
            | Self::InstallDaemonOnSubnet
            | Self::RaiseFdLimit
            | Self::OpenDaemonConfigGuide
            | Self::UpgradeServer
            | Self::SetServerEnv { .. }
            | Self::ResolveUnconfirmedHost
            | Self::ReviewUnconfirmedHosts
            | Self::ResolveAssumedRange
            | Self::ReviewUnconfirmedSubnets
            | Self::ChooseSshLogin
            | Self::UpdateCredentialSecret
            | Self::ReenterCredential
            | Self::CheckSnmpCredential
            | Self::OpenCredential
            | Self::TroubleshootDevice
            | Self::OpenScanRun
            | Self::OpenConnectedPort
            | Self::MergeDuplicateHosts
            | Self::ReportBug
            | Self::AddPaymentMethod
            | Self::OpenBilling
            | Self::RenewLicense
            | Self::ManageLicenseServers
            | Self::DownloadLicenseKey => return Vec::new(),
        };
        TroubleshootingCheck::of(target).collect()
    }

    /// Who carries this out when an AI agent works through the Issues.
    pub fn carried_out_by(&self) -> FixedBy {
        match self {
            Self::WakeDaemon
            | Self::RetryScan
            | Self::RescheduleScan
            | Self::RaiseMaxDuration
            | Self::LowerArpCutoff
            | Self::AddSubnetToScan
            | Self::NarrowScan
            | Self::RemoveSubnetFromScan
            | Self::CreateCredential
            | Self::AssignCredentialTargets
            | Self::ReassignCredential
            | Self::ChangeCredentialTarget
            | Self::CheckCredentialTarget
            | Self::CheckCredentialAddress
            | Self::CheckCredentialPort
            | Self::SetCredentialDaemonOs => FixedBy::AgentInScanopy,
            Self::OpenDaemon
            | Self::TroubleshootConnection
            | Self::UpgradeDaemon
            | Self::UpgradeDaemonBeforeSunset
            | Self::InstallDaemonOnSite
            | Self::InstallDaemonOnHypervisor
            | Self::InstallDaemonOnBridge
            | Self::InstallDaemonOnHost
            | Self::InstallDaemonOnSubnet
            | Self::RaiseFdLimit
            | Self::OpenDaemonConfigGuide
            | Self::OpenServer
            | Self::TroubleshootLicenseCheckIn
            | Self::UpgradeServer
            | Self::SetServerEnv { .. } => FixedBy::AgentOnHost,
            Self::ResolveUnconfirmedHost
            | Self::ReviewUnconfirmedHosts
            | Self::ResolveAssumedRange
            | Self::ReviewUnconfirmedSubnets
            | Self::ChooseSshLogin
            | Self::UpdateCredentialSecret
            | Self::ReenterCredential
            | Self::CheckSnmpCredential
            | Self::OpenCredential => FixedBy::AgentAfterAnswer,
            Self::TroubleshootDevice
            | Self::OpenScanRun
            | Self::OpenConnectedPort
            | Self::MergeDuplicateHosts
            | Self::ReportBug
            | Self::AddPaymentMethod
            | Self::OpenBilling
            | Self::RenewLicense
            | Self::ManageLicenseServers
            | Self::DownloadLicenseKey => FixedBy::User,
        }
    }
}

/// The action that clears an Issue, and the docs section that explains it.
#[derive(Serialize, ToSchema, Clone, Debug, PartialEq, Eq)]
pub struct IssueFix {
    pub action: IssueAction,
    /// A docs section for a fix the action can't make on its own.
    pub docs_url: Option<&'static str>,
}

impl IssueFix {
    pub fn new(action: IssueAction) -> Self {
        Self {
            action,
            docs_url: None,
        }
    }

    pub fn with_docs(action: IssueAction, docs_url: &'static str) -> Self {
        Self {
            action,
            docs_url: Some(docs_url),
        }
    }

    /// Setting `vars` on the server and restarting it, explained at `docs_url`.
    pub fn server_env(vars: &[&'static str], docs_url: &'static str) -> Self {
        Self::with_docs(
            IssueAction::SetServerEnv {
                vars: vars.to_vec(),
            },
            docs_url,
        )
    }
}

/// Docs sections the fixes link to.
pub mod docs {
    pub const SECURITY_SOFTWARE: &str = "https://scanopy.net/docs/troubleshooting/daemon-setup/#daemon-never-connects-security-software-blocks-it";
    pub const DAEMON_STATUS: &str = "https://scanopy.net/docs/reference/daemon-status/";
    pub const DAEMON_RESTART_NEEDED: &str =
        "https://scanopy.net/docs/reference/daemon-status/#restart-needed";
    pub const UPGRADE_DAEMON: &str =
        "https://scanopy.net/docs/setting-up-daemons/upgrading-daemons/";
    pub const SPLIT_SCANS: &str = "https://scanopy.net/docs/plan-your-deployment/daemons/#how-many-subnets-do-you-want-to-scan-on-this-site";
    pub const RENEW_LICENSE: &str = "https://scanopy.net/docs/self-hosted-server/maintenance/?edition=commercial#renew-the-license-key";
    pub const UPGRADE_SERVER: &str = "https://scanopy.net/docs/self-hosted-server/upgrading/";
    pub const SMTP: &str =
        "https://scanopy.net/docs/reference/server-configuration/#smtp-configuration";
    pub const RECOMMENDED_SETTINGS: &str =
        "https://scanopy.net/docs/reference/server-configuration/#recommended-settings";
    pub const SECURE_COOKIES: &str =
        "https://scanopy.net/docs/reference/server-configuration/#secure-cookies";
    pub const REVERSE_PROXY: &str =
        "https://scanopy.net/docs/reference/server-configuration/#reverse-proxy";
    pub const FD_LIMIT: &str =
        "https://scanopy.net/docs/troubleshooting/daemon-setup/#too-many-open-files-error";
    pub const DAEMON_CONFIGURATION: &str =
        "https://scanopy.net/docs/reference/daemon-configuration/";
    /// Not docs: where a fault in Scanopy with no setting to change is reported.
    pub const BUG_REPORT: &str =
        "https://github.com/scanopy/scanopy/issues/new?template=bug_report.md";
}

impl HasId for IssueActionDiscriminants {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for IssueActionDiscriminants {
    fn color(&self) -> Color {
        Color::Gray
    }

    fn icon(&self) -> Icon {
        match self {
            Self::OpenDaemon | Self::WakeDaemon => EntityDiscriminants::Daemon.icon(),
            Self::OpenServer => EntityDiscriminants::Server.icon(),
            Self::TroubleshootConnection => Icon::Unplug,
            Self::UpgradeDaemon | Self::UpgradeDaemonBeforeSunset | Self::UpgradeServer => {
                Icon::CircleArrowUp
            }
            Self::InstallDaemonOnSite => Icon::Download,
            Self::CreateCredential | Self::AssignCredentialTargets | Self::ReassignCredential => {
                EntityDiscriminants::Credential.icon()
            }
            Self::TroubleshootDevice | Self::OpenScanRun => EntityDiscriminants::Discovery.icon(),
            Self::ResolveAssumedRange | Self::ResolveUnconfirmedHost => Icon::CircleDashedCheck,
            Self::MergeDuplicateHosts => Icon::Replace,
            Self::InstallDaemonOnHypervisor
            | Self::InstallDaemonOnBridge
            | Self::InstallDaemonOnHost
            | Self::InstallDaemonOnSubnet => EntityDiscriminants::Daemon.icon(),
            Self::LowerArpCutoff
            | Self::AddSubnetToScan
            | Self::NarrowScan
            | Self::RemoveSubnetFromScan => Icon::SlidersHorizontal,
            Self::ReportBug => Icon::Bug,
            Self::RaiseFdLimit | Self::OpenDaemonConfigGuide => Icon::BookOpen,
            Self::ChangeCredentialTarget
            | Self::CheckCredentialTarget
            | Self::CheckCredentialAddress
            | Self::CheckCredentialPort
            | Self::UpdateCredentialSecret
            | Self::ReenterCredential
            | Self::SetCredentialDaemonOs
            | Self::ChooseSshLogin
            | Self::CheckSnmpCredential
            | Self::OpenCredential => Icon::KeyRound,
            Self::OpenConnectedPort => EntityDiscriminants::Interface.icon(),
            Self::RetryScan => Icon::RotateCcw,
            Self::RescheduleScan => Icon::Clock,
            Self::RaiseMaxDuration => Icon::Hourglass,
            Self::ReviewUnconfirmedHosts => EntityDiscriminants::Host.icon(),
            Self::ReviewUnconfirmedSubnets => EntityDiscriminants::Subnet.icon(),
            Self::AddPaymentMethod | Self::OpenBilling => Icon::CreditCard,
            Self::RenewLicense | Self::ManageLicenseServers | Self::DownloadLicenseKey => {
                Icon::KeyRound
            }
            Self::TroubleshootLicenseCheckIn => Icon::Unplug,
            Self::SetServerEnv => Icon::Server,
        }
    }
}

impl TypeMetadataProvider for IssueActionDiscriminants {
    /// The fix button's label.
    fn name(&self) -> &'static str {
        match self {
            Self::OpenDaemon => "Open the daemon",
            Self::OpenServer => "Open the server",
            Self::TroubleshootConnection => "Troubleshoot connection",
            Self::UpgradeDaemon | Self::UpgradeDaemonBeforeSunset => "Upgrade daemon",
            Self::WakeDaemon => "Run a scan",
            Self::InstallDaemonOnSite => "Install a daemon on this site",
            // The row and the email fill the slot with the Issue's integration.
            Self::CreateCredential => "Create {integration} credential",
            Self::AssignCredentialTargets => "Add target",
            Self::ReassignCredential => "Reassign credential",
            Self::TroubleshootDevice => "Troubleshoot",
            Self::OpenScanRun => "Open the scan that found it",
            Self::ResolveAssumedRange => "Resolve assumed range",
            Self::ResolveUnconfirmedHost => "Resolve unconfirmed host",
            Self::MergeDuplicateHosts => "Merge duplicate hosts",
            Self::InstallDaemonOnHypervisor => "Install a daemon on the hypervisor",
            Self::InstallDaemonOnBridge => "Install a daemon on the bridge",
            Self::InstallDaemonOnHost => "Install the daemon on the host",
            Self::InstallDaemonOnSubnet => "Install a daemon on the subnet",
            Self::LowerArpCutoff => "Lower the ARP Scan Cutoff",
            Self::AddSubnetToScan => "Add the subnet to the scan",
            Self::NarrowScan => "Narrow the scan",
            Self::RemoveSubnetFromScan => "Remove the subnet from the scan",
            Self::ReportBug => "Report a bug",
            Self::RaiseFdLimit => "How to raise the limit",
            Self::OpenDaemonConfigGuide => "Open the daemon configuration guide",
            Self::ChangeCredentialTarget => "Change the credential's target",
            Self::CheckCredentialTarget => "Check the credential's target",
            Self::CheckCredentialAddress => "Check the address and port",
            Self::CheckCredentialPort => "Check the credential's port",
            Self::UpdateCredentialSecret => "Update the secret",
            Self::ReenterCredential => "Re-enter the credential",
            Self::SetCredentialDaemonOs => "Set the credential's daemon OS",
            Self::ChooseSshLogin => "Choose an SSH login",
            Self::CheckSnmpCredential => "Check the SNMP credential",
            Self::OpenCredential => "Open the credential",
            Self::OpenConnectedPort => "Open the port",
            Self::RetryScan => "Run scan again",
            Self::RescheduleScan => "Change schedule",
            Self::RaiseMaxDuration => "Raise max duration",
            Self::ReviewUnconfirmedHosts => "Review hosts",
            Self::ReviewUnconfirmedSubnets => "Review subnets",
            Self::AddPaymentMethod => "Add payment method",
            Self::OpenBilling => "Open billing",
            Self::RenewLicense => "Renew license",
            Self::ManageLicenseServers => "Manage servers",
            Self::TroubleshootLicenseCheckIn => "Troubleshoot check-ins",
            Self::DownloadLicenseKey => "Download renewed key",
            Self::UpgradeServer => "How to upgrade",
            Self::SetServerEnv => "How to fix",
        }
    }
}

impl Issue {
    /// The fix button's label: the action's name, with the Issue's integration filled into the
    /// slot a name carries (`Create {integration} credential`). The row fills it the same way
    /// (`issueActionLabel`).
    pub fn fix_label(&self) -> String {
        fill(
            IssueActionDiscriminants::from(&self.fix().action).name(),
            &self.title_params(),
        )
    }
}

impl IssueDiscriminants {
    /// What clears an Issue of this type, unless the Issue's driver names its own fix
    /// ([`Issue::driver`]): a daemon's health, a scan's terminal reason or a warning's code.
    pub fn fix(self) -> IssueFix {
        use IssueAction as A;
        match self {
            Self::DaemonHealth => IssueFix::with_docs(A::OpenDaemon, docs::DAEMON_STATUS),
            Self::UncoveredIntegration => IssueFix::new(A::CreateCredential),
            Self::TargetlessCredential => IssueFix::new(A::AssignCredentialTargets),
            Self::CredentialUnansweredOnDaemonHost => IssueFix::new(A::ReassignCredential),
            Self::SiteWithoutDaemon => IssueFix::new(A::InstallDaemonOnSite),
            Self::RunWarnings => IssueFix::new(A::OpenScanRun),
            Self::FailedScans => IssueFix::new(A::RetryScan),
            Self::UnconfirmedHosts => IssueFix::new(A::ReviewUnconfirmedHosts),
            Self::UnconfirmedSubnets => IssueFix::new(A::ReviewUnconfirmedSubnets),
            Self::MissingPaymentMethod | Self::TrialEndingWithoutPayment => {
                IssueFix::new(A::AddPaymentMethod)
            }
            // Accepting the quote ends the loss, and Billing is where Accept sits.
            Self::TrialEndingWithQuote | Self::BillingPastDue => IssueFix::new(A::OpenBilling),
            Self::LicenseExpiring => IssueFix::with_docs(A::RenewLicense, docs::RENEW_LICENSE),
            Self::LicenseInstanceLimit => IssueFix::new(A::ManageLicenseServers),
            Self::ServerHealth => IssueFix::new(A::OpenServer),
            Self::AirGappedKeyExpiring | Self::AirGappedRenewalInvoice => {
                IssueFix::new(A::DownloadLicenseKey)
            }
            Self::UpgradeAvailable => IssueFix::with_docs(A::UpgradeServer, docs::UPGRADE_SERVER),
            Self::EmailDeliveryFailing => IssueFix::server_env(
                &[
                    "SCANOPY_SMTP_PASSWORD",
                    "SCANOPY_SMTP_USERNAME",
                    "SCANOPY_SMTP_RELAY",
                    "SCANOPY_SMTP_PORT",
                ],
                docs::SMTP,
            ),
            Self::PublicUrlNotSet => {
                IssueFix::server_env(&["SCANOPY_PUBLIC_URL"], docs::RECOMMENDED_SETTINGS)
            }
            Self::DefaultDatabasePassword => IssueFix::server_env(
                &["POSTGRES_PASSWORD", "SCANOPY_DATABASE_URL"],
                docs::RECOMMENDED_SETTINGS,
            ),
            Self::InsecureSessionCookies => IssueFix::server_env(
                &["SCANOPY_USE_SECURE_SESSION_COOKIES"],
                docs::SECURE_COOKIES,
            ),
            Self::ClientIpSourceNotSet => {
                IssueFix::server_env(&["SCANOPY_CLIENT_IP_SOURCE"], docs::REVERSE_PROXY)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strum::IntoEnumIterator;

    /// Checks run on the host, so an action that names some is one an agent carries out there.
    #[test]
    fn an_action_with_checks_is_carried_out_on_the_host() {
        let issues = IssueDiscriminants::iter().flat_map(IssueDiscriminants::sample_issues);
        for action in issues.map(|issue| issue.fix().action) {
            assert!(
                action.checks().is_empty() || action.carried_out_by() == FixedBy::AgentOnHost,
                "{action:?}"
            );
        }
    }

    /// Every action has a button label.
    #[test]
    fn every_action_has_a_label() {
        for action in IssueActionDiscriminants::iter() {
            assert!(!action.name().is_empty(), "{action:?} has no label");
        }
    }
}
