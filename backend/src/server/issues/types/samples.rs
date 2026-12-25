//! One Issue of every shape each type lists, with placeholder ids and names. The parity tests render
//! each one, and `issue-samples.json` carries them with the English the email renders, which the
//! Issues row is checked against.

use super::*;
use strum::IntoEnumIterator;

use crate::daemon::discovery::types::warnings::warning_from_value;

const DAEMON: Uuid = Uuid::from_u128(0xd1);
const SITE: Uuid = Uuid::from_u128(0x51);
const SERVER: Uuid = Uuid::from_u128(0x5e);
const HOST: Uuid = Uuid::from_u128(0xa1);
const OTHER_HOST: Uuid = Uuid::from_u128(0xa2);
const CREDENTIAL: Uuid = Uuid::from_u128(0xc1);
const SCAN: Uuid = Uuid::from_u128(0x5c);
const RUN: Uuid = Uuid::from_u128(0x7e);
const SUBNET: Uuid = Uuid::from_u128(0x5b);
const INTERFACE: Uuid = Uuid::from_u128(0x1f);

/// A date far enough out that every sample reads the same on any day the fixture is written.
fn date(day: u32) -> DateTime<Utc> {
    chrono::NaiveDate::from_ymd_opt(2030, 6, day)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|d| d.and_utc())
        .unwrap_or_default()
}

fn version(text: &str) -> semver::Version {
    semver::Version::parse(text).unwrap_or_else(|_| semver::Version::new(0, 0, 0))
}

/// One warning of `code`, read from an object that carries every field a warning takes, as a
/// stored report would. A code whose fields this object lacks reads back as `Unknown`, which the
/// samples test catches.
pub fn sample_warning(code: DiscoveryWarningCode) -> DiscoveryWarning {
    use DiscoveryWarningCode as C;
    let mut value = serde_json::json!({ "code": code });
    for part in [
        serde_json::json!({
            "address": "10.0.0.5",
            "addresses": ["10.0.0.7"],
            "addresses_pinged": 256,
            "addresses_swept": 256,
            "bridge": "vmbr0",
            "candidate_host_ids": [HOST, OTHER_HOST],
            "budget_seconds": 60,
            "cidr": "10.0.0.0/24",
            "cidrs_left_out": ["10.1.0.0/16"],
            "concurrency": 16,
            "consequence": "SomeLinksLost",
            "count": 3,
        }),
        serde_json::json!({
            "credential_id": CREDENTIAL,
            "cutoff": 20,
            "daemon_version": "0.16.0",
            "declined": 2,
            "detail": "connection timed out",
            "discarded": 2,
            "elided": 3,
            "expected_concurrency": 64,
            "fd_limit": 256,
            "filters": ["eth9"],
            "first": "Snmp",
            "group": "Lldp",
            "guest": "web-01",
            "host_id": HOST,
            "hours": 2,
            "hosts_not_scanned": 12,
            "hypervisor": "pve-01",
            "identifier": "00:11:22:33:44:55",
            "if_descr": "Gi1/0/12",
            "integration": "Snmp",
            "interface_id": INTERFACE,
            "interfaces": ["eth0"],
            "kept": 5,
            "last_unsupported_daemon_version": "0.16.0",
            "lowest_batch_size": 8,
            "minutes": 30,
        }),
        serde_json::json!({
            "minutes_remaining": 5,
            "neighbours": 4,
            "phase": "icmp_sweep",
            "port_desc": "uplink",
            "port_id": "Gi0/1",
            "ports": [161],
            "reductions": 2,
            "remote_host_id": OTHER_HOST,
            "second": "DockerProxy",
            "seconds": 600,
            "seen_by_host_ids": [HOST],
            "snmp_version": "V2c",
            "stuck_secs": 60,
            "subnet_addresses": 256,
            "subnet_id": SUBNET,
            "sys_name": "core-sw-01",
            "sys_names": ["core-sw-01"],
            "via": "Neighbour",
            "vm": "DockerDesktop",
            "widened_by_vlan": false,
        }),
        serde_json::json!({
            "actual": "Windows",
            "actual_os": "windows",
            "cause": "TimedOut",
            "collected": 4,
            "declared": "Unix",
            "dropped": 2,
            "expected": 8,
            "failures": [{ "group": "Lldp", "cause": "TimedOut" }],
            "gap": { "type": "ParsesCredentialType" },
            "limit": 1000,
            "misplaced": 1,
            "observed": 3,
            "source": "IfNumber",
            "total": 10,
            "unresolved": 2,
        }),
    ] {
        if let (Some(value), serde_json::Value::Object(part)) = (value.as_object_mut(), part) {
            value.extend(part);
        }
    }
    // Two fields take a count on one warning and a list on others.
    match code {
        C::FdbResolutionIncomplete => value["interfaces"] = serde_json::json!(3),
        C::SubnetProbedWithoutInterface | C::SubnetTooLargeToScan => {
            value["addresses"] = serde_json::json!(256)
        }
        _ => {}
    }
    warning_from_value(value)
}

impl IssueDiscriminants {
    /// Every Issue this type can list, by the shapes its data takes: each daemon status, scan
    /// ending and warning code that raises one, and each optional detail present and absent.
    pub fn sample_issues(self) -> Vec<Issue> {
        use IssueDiscriminants as T;
        match self {
            T::DaemonHealth => DaemonHealth::iter()
                .filter(|health| health.issue_name().is_some())
                .map(|health| Issue::DaemonHealth {
                    daemon_id: DAEMON,
                    name: "edge-01".to_string(),
                    site_id: SITE,
                    health,
                    sunset: (health == DaemonHealth::Deprecated).then(|| date(1)),
                })
                .collect(),
            T::UncoveredIntegration => [CredentialIntegration::Snmp, CredentialIntegration::Docker]
                .into_iter()
                .map(|integration| Issue::UncoveredIntegration {
                    integration,
                    host_ids: vec![HOST, OTHER_HOST],
                    site_ids: vec![SITE],
                })
                .collect(),
            T::TargetlessCredential => vec![Issue::TargetlessCredential {
                credential_id: CREDENTIAL,
                name: "Core switches".to_string(),
                integration: CredentialIntegration::Snmp,
            }],
            T::CredentialUnansweredOnDaemonHost => [vec![OTHER_HOST], vec![]]
                .into_iter()
                .map(|host_ids| Issue::CredentialUnansweredOnDaemonHost {
                    credential_id: CREDENTIAL,
                    name: "Core switches".to_string(),
                    integration: CredentialIntegration::Snmp,
                    daemon_host_ids: vec![HOST],
                    site_ids: if host_ids.is_empty() {
                        vec![]
                    } else {
                        vec![SITE]
                    },
                    host_ids,
                    warnings: vec![sample_warning(DiscoveryWarningCode::CredentialUnreachable)],
                })
                .collect(),
            T::SiteWithoutDaemon => vec![Issue::SiteWithoutDaemon {
                site_id: SITE,
                name: "Branch".to_string(),
            }],
            T::RunWarnings => DiscoveryWarningCode::iter()
                .filter(|code| code.is_setup_issue())
                .map(|code| Issue::RunWarnings {
                    daemon_id: DAEMON,
                    daemon_name: "edge-01".to_string(),
                    site_id: SITE,
                    discovery_id: RUN,
                    scan_ids: vec![SCAN],
                    code,
                    warnings: vec![sample_warning(code)],
                })
                .collect(),
            T::FailedScans => DiscoveryTerminalReason::iter()
                .filter(|reason| reason.issue_fix().is_some())
                .map(|reason| Issue::FailedScans {
                    daemon_id: DAEMON,
                    daemon_name: "edge-01".to_string(),
                    site_id: SITE,
                    reason,
                    scans: vec![FailedScan {
                        scan_id: SCAN,
                        name: "Office LAN".to_string(),
                        run_id: RUN,
                        error: (reason == DiscoveryTerminalReason::DaemonReportedFailure)
                            .then(|| "SNMP walk aborted".to_string()),
                        next_run_full: true,
                    }],
                })
                .collect(),
            T::UnconfirmedHosts => vec![Issue::UnconfirmedHosts {
                site_id: SITE,
                count: 3,
            }],
            T::UnconfirmedSubnets => vec![Issue::UnconfirmedSubnets {
                site_id: SITE,
                count: 2,
            }],
            T::MissingPaymentMethod => vec![Issue::MissingPaymentMethod { renews_at: date(1) }],
            T::TrialEndingWithoutPayment => {
                vec![Issue::TrialEndingWithoutPayment { trial_end: date(1) }]
            }
            T::TrialEndingWithQuote => vec![Issue::TrialEndingWithQuote { trial_end: date(1) }],
            T::BillingPastDue => vec![Issue::BillingPastDue {}],
            T::LicenseExpiring => vec![Issue::LicenseExpiring {
                expires_at: date(1),
                lockout_at: date(15),
            }],
            T::LicenseInstanceLimit => vec![Issue::LicenseInstanceLimit {
                active: 3,
                limit: 2,
            }],
            T::ServerHealth => crate::server::servers::r#impl::health::ServerHealth::iter()
                .filter(|health| health.issue_name().is_some())
                .map(|health| Issue::ServerHealth {
                    server_id: SERVER,
                    name: "Production server".to_string(),
                    health,
                    lockout_at: (health
                        == crate::server::servers::r#impl::health::ServerHealth::NotCheckingIn)
                        .then(|| date(15)),
                })
                .collect(),
            T::AirGappedKeyExpiring => vec![Issue::AirGappedKeyExpiring {
                valid_through: date(1),
            }],
            T::AirGappedRenewalInvoice => vec![Issue::AirGappedRenewalInvoice {
                valid_through: date(1),
            }],
            T::UpgradeAvailable => vec![Issue::UpgradeAvailable {
                server_version: version("0.20.2"),
                version: version("0.21.0"),
                release_notes_url: "https://github.com/scanopy/scanopy/releases".to_string(),
            }],
            T::EmailDeliveryFailing => [None, Some("535 authentication failed".to_string())]
                .into_iter()
                .map(|error| Issue::EmailDeliveryFailing {
                    placeholder_password: false,
                    error,
                })
                .collect(),
            T::PublicUrlNotSet => vec![Issue::PublicUrlNotSet {
                public_url: "http://localhost:60072".to_string(),
                email: true,
                oidc: false,
            }],
            T::DefaultDatabasePassword => vec![Issue::DefaultDatabasePassword {}],
            T::InsecureSessionCookies => vec![Issue::InsecureSessionCookies {}],
            T::ClientIpSourceNotSet => vec![Issue::ClientIpSourceNotSet {}],
        }
    }
}

/// One sample Issue as the list serves it, with the English its email card shows. The Issues row,
/// rendered in English, must show the same.
#[derive(Serialize, Debug)]
pub struct IssueSample {
    pub entry: IssueEntry,
    pub name: String,
    pub sentence: String,
    pub category: IssueCategory,
    pub priority: IssuePriority,
    pub action: String,
}

impl IssueSample {
    /// `item` as a self-hosted server lists it, with the sample hosts and credential named.
    pub fn of(item: Issue) -> Self {
        let names = SubjectNames::from([
            (HOST, "core-switch".to_string()),
            (OTHER_HOST, "core-switch-2".to_string()),
            (CREDENTIAL, "SNMP core".to_string()),
        ]);
        Self {
            name: item.title(),
            sentence: item.sentence(),
            category: item.issue_category(),
            priority: item.priority(),
            action: item.fix_label(),
            entry: IssueEntry::new(item, false, &names),
        }
    }

    /// Every type's samples.
    pub fn all() -> Vec<Self> {
        IssueDiscriminants::iter()
            .flat_map(IssueDiscriminants::sample_issues)
            .map(Self::of)
            .collect()
    }
}
