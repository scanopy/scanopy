//! What clears an Issue: the action the user takes, with its button label and fix sentence, and
//! the docs section beside it. Every Issue type names one ([`IssueDiscriminants::fix`]), so a new
//! type doesn't compile until it says how it is cleared.

use super::*;

/// What the user does to clear an Issue. The Issue row carries the ids the action needs (the
/// daemon to open, the hosts to pre-assign), so an action holds only what the row doesn't.
#[derive(Serialize, ToSchema, Clone, Debug, PartialEq, Eq, EnumDiscriminants)]
#[strum_discriminants(derive(Serialize, IntoStaticStr, EnumIter, Hash))]
#[serde(tag = "type")]
pub enum IssueAction {
    /// Open the daemon's page.
    #[schema(title = "OpenDaemon")]
    OpenDaemon,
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
    /// The fix the warning code names in the UI's per-code table.
    #[schema(title = "FixWarning")]
    FixWarning,
    /// Run the scans again.
    #[schema(title = "RetryScan")]
    RetryScan,
    /// Open the run, whose error and the daemon's logs say what failed.
    #[schema(title = "OpenRun")]
    OpenRun,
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
    pub const UPGRADE_DAEMON: &str =
        "https://scanopy.net/docs/setting-up-daemons/upgrading-daemons/";
    pub const SPLIT_SCANS: &str = "https://scanopy.net/docs/plan-your-deployment/daemons/#how-many-subnets-do-you-want-to-scan-on-this-site";
    pub const RENEW_LICENSE: &str =
        "https://scanopy.net/docs/self-hosted-server/maintenance/#renew-the-license-key";
    pub const UPGRADE_SERVER: &str = "https://scanopy.net/docs/self-hosted-server/upgrading/";
    pub const SMTP: &str =
        "https://scanopy.net/docs/reference/server-configuration/#smtp-configuration";
    pub const RECOMMENDED_SETTINGS: &str =
        "https://scanopy.net/docs/self-hosted-server/installation/#4-review-recommended-settings";
    pub const SECURE_COOKIES: &str =
        "https://scanopy.net/docs/reference/server-configuration/#secure-cookies";
    pub const REVERSE_PROXY: &str =
        "https://scanopy.net/docs/reference/server-configuration/#reverse-proxy";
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
            Self::TroubleshootConnection => Icon::Unplug,
            Self::UpgradeDaemon | Self::UpgradeDaemonBeforeSunset | Self::UpgradeServer => {
                Icon::CircleArrowUp
            }
            Self::InstallDaemonOnSite => Icon::Download,
            Self::CreateCredential | Self::AssignCredentialTargets | Self::ReassignCredential => {
                EntityDiscriminants::Credential.icon()
            }
            Self::FixWarning => Icon::Wrench,
            Self::RetryScan => Icon::RotateCcw,
            Self::OpenRun => Icon::ScanSearch,
            Self::RescheduleScan => Icon::Clock,
            Self::RaiseMaxDuration => Icon::Hourglass,
            Self::ReviewUnconfirmedHosts => EntityDiscriminants::Host.icon(),
            Self::ReviewUnconfirmedSubnets => EntityDiscriminants::Subnet.icon(),
            Self::AddPaymentMethod | Self::OpenBilling => Icon::CreditCard,
            Self::RenewLicense | Self::ManageLicenseServers => Icon::KeyRound,
            Self::SetServerEnv => Icon::Server,
        }
    }
}

impl TypeMetadataProvider for IssueActionDiscriminants {
    /// The fix button's label.
    fn name(&self) -> &'static str {
        match self {
            Self::OpenDaemon => "Open the daemon",
            Self::TroubleshootConnection => "Troubleshoot connection",
            Self::UpgradeDaemon | Self::UpgradeDaemonBeforeSunset => "Upgrade daemon",
            Self::WakeDaemon => "Run a scan",
            Self::InstallDaemonOnSite => "Install a daemon on this site",
            // The row and the email fill the slot with the Issue's integration.
            Self::CreateCredential => "Create {integration} credential",
            Self::AssignCredentialTargets => "Add target",
            Self::ReassignCredential => "Reassign credential",
            Self::FixWarning => "Fix the warning",
            Self::RetryScan => "Run scan again",
            Self::OpenRun => "Open the run",
            Self::RescheduleScan => "Change schedule",
            Self::RaiseMaxDuration => "Raise max duration",
            Self::ReviewUnconfirmedHosts => "Review hosts",
            Self::ReviewUnconfirmedSubnets => "Review subnets",
            Self::AddPaymentMethod => "Add payment method",
            Self::OpenBilling => "Update payment method",
            Self::RenewLicense => "Renew license",
            Self::ManageLicenseServers => "Manage servers",
            Self::UpgradeServer => "How to upgrade",
            Self::SetServerEnv => "Show the settings",
        }
    }

    /// The fix sentence an Issue row and an Issue email show.
    fn description(&self) -> &'static str {
        match self {
            Self::OpenDaemon => "The daemon's page shows its status and what to change.",
            Self::TroubleshootConnection => {
                "The daemon has to be running and able to reach the server."
            }
            Self::UpgradeDaemon => "Install the current release on the daemon's machine.",
            // Date-free: the Issue email puts the sunset date from `applicable_sunset` after it.
            Self::UpgradeDaemonBeforeSunset => {
                "Support for the daemon's release ends on its sunset date, and the server rejects it after that. Upgrade it before then."
            }
            Self::WakeDaemon => {
                "The daemon has run no discovery in 30 days, so it is on standby. Run one of its scans to wake it."
            }
            Self::InstallDaemonOnSite => "Install a daemon on a machine at the site.",
            Self::CreateCredential => {
                "Add a credential for the integration, assigned to the hosts that run it."
            }
            Self::AssignCredentialTargets => {
                "Assign the credential to a site or host, or add it to a discovery, so a daemon tries it."
            }
            Self::ReassignCredential => {
                "Assign the credential to the host the device is on, and remove the daemon's own host."
            }
            Self::FixWarning => {
                "Each warning names its own fix: a setting to change, a credential to add, or a device to check."
            }
            Self::RetryScan => "What stopped the scan doesn't stop the next run.",
            Self::OpenRun => {
                "The run shows its error, and the command that prints the daemon's log lines for it."
            }
            Self::RescheduleScan => "Another scan on the same daemon was running at this time.",
            Self::RaiseMaxDuration => {
                "The scan needs more than its Max Discovery Duration, or fewer subnets per daemon."
            }
            Self::ReviewUnconfirmedHosts => {
                "Confirm, merge or dismiss the hosts other devices reported."
            }
            Self::ReviewUnconfirmedSubnets => {
                "Confirm, merge or dismiss the subnets other devices reported."
            }
            Self::AddPaymentMethod => "Add a payment method so the subscription keeps running.",
            Self::OpenBilling => {
                "The last payment failed. Update the payment method under Settings, Billing."
            }
            Self::RenewLicense => {
                "Renew the license under License in Scanopy Cloud, then give the server the new key."
            }
            Self::ManageLicenseServers => {
                "Delete servers you no longer run under License in Scanopy Cloud, or restart staging and test servers with SCANOPY_NON_PRODUCTION=true."
            }
            Self::UpgradeServer => {
                "Upgrade the server to the latest release. Setting SCANOPY_DISABLE_UPDATE_CHECK=true also clears this."
            }
            Self::SetServerEnv => "Set these variables on the server, then restart it.",
        }
    }
}

impl IssueDiscriminants {
    /// What clears an Issue of this type. A DaemonHealth row takes its status's fix
    /// ([`DaemonHealth::issue_fix`]) and a FailedScans row its reason's
    /// ([`DiscoveryTerminalReason::issue_fix`]); the type's own value is their fallback.
    pub fn fix(self) -> IssueFix {
        use IssueAction as A;
        match self {
            Self::DaemonHealth => IssueFix::with_docs(A::OpenDaemon, docs::DAEMON_STATUS),
            Self::UncoveredIntegration => IssueFix::new(A::CreateCredential),
            Self::TargetlessCredential => IssueFix::new(A::AssignCredentialTargets),
            Self::CredentialUnansweredOnDaemonHost => IssueFix::new(A::ReassignCredential),
            Self::SiteWithoutDaemon => IssueFix::new(A::InstallDaemonOnSite),
            Self::RunWarnings => IssueFix::new(A::FixWarning),
            Self::FailedScans => IssueFix::new(A::OpenRun),
            Self::UnconfirmedHosts => IssueFix::new(A::ReviewUnconfirmedHosts),
            Self::UnconfirmedSubnets => IssueFix::new(A::ReviewUnconfirmedSubnets),
            Self::MissingPaymentMethod | Self::TrialEndingWithoutPayment => {
                IssueFix::new(A::AddPaymentMethod)
            }
            Self::BillingPastDue => IssueFix::new(A::OpenBilling),
            Self::LicenseExpiring | Self::LicenseGrace => {
                IssueFix::with_docs(A::RenewLicense, docs::RENEW_LICENSE)
            }
            Self::LicenseInstanceLimit => IssueFix::new(A::ManageLicenseServers),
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

    /// Every action has a button label and a fix sentence.
    #[test]
    fn every_action_has_a_label_and_a_fix_sentence() {
        for action in IssueActionDiscriminants::iter() {
            assert!(!action.name().is_empty(), "{action:?} has no label");
            assert!(
                !action.description().is_empty(),
                "{action:?} has no fix sentence"
            );
        }
    }
}
