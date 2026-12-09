//! What an Issue shows, wh.map(|i| params([("integration", text(i.name()))]))ch its row in the Issues tab and its email card both read: its name,
//! sentence, category, priority and fix, each its driver's override or else its type's value
//! ([`Issue::driver`]).

use super::*;

/// A sentence that names one Issue's dates, counts or versions, after or in place of the
/// sentence its type or driver says. The name is the template; `{named}` slots take the Issue's
/// own values ([`IssueSentencePart::Detail`]).
#[derive(
    Serialize, Deserialize, ToSchema, Clone, Copy, Debug, PartialEq, Eq, EnumIter, IntoStaticStr,
)]
pub enum IssueDetail {
    SupportEndsOn,
    NextRunFull,
    OtherHostsRunIntegration,
    UnconfirmedHostCount,
    UnconfirmedSubnetCount,
    TrialEndsOn,
    RenewsOn,
    LicenseRanOut,
    LicenseRunsOut,
    LicenseInstanceCounts,
    ServerLastCheckIn,
    ServerLastCheckInIp,
    ServerLastCheckInVersion,
    ServerLastCheckInVersionIp,
    AirGappedKeyEnds,
    UpgradeAvailableVersions,
    EmailError,
    PublicUrlPointsAt,
}

impl HasId for IssueDetail {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for IssueDetail {
    fn color(&self) -> Color {
        Color::Gray
    }

    fn icon(&self) -> Icon {
        Icon::Info
    }
}

impl TypeMetadataProvider for IssueDetail {
    /// The sentence, with `{named}` slots. A date slot reads as a long date.
    fn name(&self) -> &'static str {
        match self {
            Self::SupportEndsOn => "The sunset date is {date}.",
            Self::NextRunFull => "A full scan that doesn't finish runs in full again next time.",
            Self::OtherHostsRunIntegration => "{count} other hosts on this site run {integration}.",
            Self::UnconfirmedHostCount => {
                "{count} host(s) are known only from another device's report."
            }
            Self::UnconfirmedSubnetCount => {
                "{count} subnet(s) are known only from another device's report."
            }
            Self::TrialEndsOn => "The trial ends on {date}.",
            Self::RenewsOn => "The subscription renews on {date}.",
            Self::LicenseRanOut => {
                "The license ran out on {date}. The server turns read-only on {lockout}."
            }
            Self::LicenseRunsOut => {
                "The license runs out on {date}. The server turns read-only on {lockout}."
            }
            Self::LicenseInstanceCounts => {
                "The key is active on {active} servers, and the plan covers {limit}."
            }
            Self::ServerLastCheckIn => {
                "The last check-in was on {date}. The server turns read-only on {lockout}."
            }
            Self::ServerLastCheckInIp => {
                "The last check-in was on {date} from a server at {ip}. The server turns read-only on {lockout}."
            }
            Self::ServerLastCheckInVersion => {
                "The last check-in was on {date} from a server running v{version}. The server turns read-only on {lockout}."
            }
            Self::ServerLastCheckInVersionIp => {
                "The last check-in was on {date} from a server running v{version} at {ip}. The server turns read-only on {lockout}."
            }
            Self::AirGappedKeyEnds => "The paid period ends on {date}.",
            Self::UpgradeAvailableVersions => {
                "Scanopy v{latest} is out. This server runs v{current}."
            }
            Self::EmailError => "The last send failed: {error}",
            Self::PublicUrlPointsAt => "Links point at {url} now.",
        }
    }
}

/// A value a detail's slot takes.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", content = "value")]
pub enum IssueParam {
    /// Text, read as written.
    #[schema(title = "Text")]
    Text(String),
    /// A count, read as a number.
    #[schema(title = "Count")]
    Count(u64),
    /// Read as a long date: "December 4, 2026", in UTC.
    #[schema(title = "Date")]
    Date(DateTime<Utc>),
}

impl IssueParam {
    /// The value as the English email reads it.
    pub fn render_en(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Count(count) => count.to_string(),
            Self::Date(at) => at.format("%B %-d, %Y").to_string(),
        }
    }
}

/// The values of a name's or a detail's `{named}` slots.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, Default, PartialEq, Eq)]
#[serde(transparent)]
pub struct IssueParams(pub std::collections::BTreeMap<String, IssueParam>);

impl std::ops::Deref for IssueParams {
    type Target = std::collections::BTreeMap<String, IssueParam>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl FromIterator<(String, IssueParam)> for IssueParams {
    fn from_iter<I: IntoIterator<Item = (String, IssueParam)>>(iter: I) -> Self {
        Self(iter.into_iter().collect())
    }
}

/// `pairs` as slot values.
pub fn params<const N: usize>(pairs: [(&str, IssueParam); N]) -> IssueParams {
    pairs
        .into_iter()
        .map(|(slot, value)| (slot.to_string(), value))
        .collect()
}

/// One part of what an Issue says, in order. The list serves them on each entry, and the row
/// renders each through its translated metadata.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type")]
pub enum IssueSentencePart {
    /// The driver's `issue_sentence` ([`IssueOverrides`]), else the type's description.
    #[schema(title = "Main")]
    Main,
    /// The type's own description, beside a driver's sentence.
    #[schema(title = "TypeDescription")]
    TypeDescription,
    /// A detail with its slots' values.
    #[schema(title = "Detail")]
    Detail {
        detail: IssueDetail,
        params: IssueParams,
    },
    /// Text a daemon or the server reported, as a sentence.
    #[schema(title = "Reported")]
    Reported {
        /// The reported text, as the daemon or server sent it.
        text: String,
    },
}

/// `template` with each `{slot}` that `params` names filled.
pub fn fill(template: &str, params: &IssueParams) -> String {
    let mut out = template.to_string();
    for (slot, value) in params.iter() {
        out = out.replace(&format!("{{{slot}}}"), &value.render_en());
    }
    out
}

/// Text a daemon or the server sent, which often ends without a full stop, as a sentence.
pub fn as_sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

impl Issue {
    /// The value this Issue carries that overrides how its type reads ([`IssueOverrides`]): a
    /// daemon's health, a failed scan's terminal reason, a run warning's code, and the
    /// IntegrationWithoutCredential code an uncovered integration is named by. The UI picks the same
    /// driver by the same fields (`issueDriverOf`).
    pub fn driver(&self) -> Option<&dyn IssueOverrides> {
        const UNCOVERED: DiscoveryWarningCode = DiscoveryWarningCode::IntegrationWithoutCredential;
        match self {
            Self::DaemonHealth { health, .. } => Some(health),
            Self::FailedScans { reason, .. } => Some(reason),
            Self::RunWarnings { code, .. } => Some(code),
            Self::UncoveredIntegration { .. } => Some(&UNCOVERED),
            _ => None,
        }
    }

    /// What clears this Issue: its driver's fix, else its type's.
    pub fn fix(&self) -> IssueFix {
        self.driver()
            .and_then(|d| d.issue_fix())
            .unwrap_or_else(|| IssueDiscriminants::from(self).fix())
    }

    /// What this Issue's fix is about, which the Issues list groups by: its driver's category,
    /// else its type's.
    pub fn issue_category(&self) -> IssueCategory {
        self.driver()
            .and_then(|d| d.issue_category())
            .unwrap_or_else(|| IssueDiscriminants::from(self).issue_category())
    }

    /// How urgent this Issue is: its driver's priority, else its type's.
    pub fn priority(&self) -> IssuePriority {
        self.driver()
            .and_then(|d| d.issue_priority())
            .unwrap_or_else(|| IssueDiscriminants::from(self).priority())
    }

    /// What the Issue is called: its driver's name, else its type's, with the `{integration}` or
    /// `{vm}` slot a name carries filled from the Issue, or from a run warning's first warning.
    pub fn title(&self) -> String {
        let template = self
            .driver()
            .and_then(|d| d.issue_name())
            .unwrap_or_else(|| IssueDiscriminants::from(self).name());
        fill(template, &self.title_params())
    }

    /// The values of the slots a name can carry.
    pub fn title_params(&self) -> IssueParams {
        let text = |s: &str| IssueParam::Text(s.to_string());
        match self {
            Self::UncoveredIntegration { integration, .. }
            | Self::TargetlessCredential { integration, .. }
            | Self::CredentialUnansweredOnDaemonHost { integration, .. } => {
                params([("integration", text(integration.name()))])
            }
            Self::RunWarnings { warnings, .. } => match warnings.first() {
                Some(DiscoveryWarning::DaemonInDesktopVm { vm }) => {
                    params([("vm", text(vm.name()))])
                }
                Some(DiscoveryWarning::IntegrationWithoutCredential { integration, .. }) => {
                    params([("integration", text(integration.name()))])
                }
                Some(warning) => warning
                    .integration()
                    .map(|i| params([("integration", text(i.name()))]))
                    .unwrap_or_default(),
                None => IssueParams::default(),
            },
            _ => IssueParams::default(),
        }
    }

    /// What the Issue says, in order: the parts the Issues row and the Issue emails both show.
    /// The list serves them on each entry, and the row renders each (`issueSentenceOf`).
    /// `issue-samples.json` holds the row to the email's English.
    pub fn sentence_parts(&self) -> Vec<IssueSentencePart> {
        use IssueDetail as D;
        use IssueSentencePart as P;
        let date = |at: &DateTime<Utc>| IssueParam::Date(*at);
        let text = |s: String| IssueParam::Text(s);
        let part = |detail: IssueDetail, pairs: Vec<(&'static str, IssueParam)>| P::Detail {
            detail,
            params: pairs
                .into_iter()
                .map(|(slot, value)| (slot.to_string(), value))
                .collect(),
        };
        match self {
            Self::DaemonHealth { sunset, .. } => std::iter::once(P::Main)
                .chain(sunset.map(|at| part(D::SupportEndsOn, vec![("date", date(&at))])))
                .collect(),
            Self::FailedScans { scans, .. } => {
                let mut parts = vec![P::Main];
                if let Some(error) = scans.first().and_then(|s| s.error.as_deref()) {
                    parts.push(P::Reported {
                        text: as_sentence(error),
                    });
                }
                parts.push(P::TypeDescription);
                if scans.iter().any(|s| s.next_run_full) {
                    parts.push(part(D::NextRunFull, Vec::new()));
                }
                parts
            }
            Self::CredentialUnansweredOnDaemonHost {
                integration,
                host_ids,
                ..
            } => std::iter::once(P::Main)
                .chain((!host_ids.is_empty()).then(|| {
                    part(
                        D::OtherHostsRunIntegration,
                        vec![
                            ("count", IssueParam::Count(host_ids.len() as u64)),
                            ("integration", text(integration.name().to_string())),
                        ],
                    )
                }))
                .collect(),
            Self::UnconfirmedHosts { count, .. } => vec![part(
                D::UnconfirmedHostCount,
                vec![("count", IssueParam::Count(*count))],
            )],
            Self::UnconfirmedSubnets { count, .. } => vec![part(
                D::UnconfirmedSubnetCount,
                vec![("count", IssueParam::Count(*count))],
            )],
            Self::TrialEndingWithoutPayment { trial_end } => vec![
                P::Main,
                part(D::TrialEndsOn, vec![("date", date(trial_end))]),
            ],
            Self::MissingPaymentMethod { renews_at } => {
                vec![P::Main, part(D::RenewsOn, vec![("date", date(renews_at))])]
            }
            Self::LicenseExpiring {
                expires_at,
                lockout_at,
            } => {
                let detail = if *expires_at <= crate::server::shared::clock::now() {
                    D::LicenseRanOut
                } else {
                    D::LicenseRunsOut
                };
                vec![
                    P::Main,
                    part(
                        detail,
                        vec![("date", date(expires_at)), ("lockout", date(lockout_at))],
                    ),
                ]
            }
            Self::LicenseInstanceLimit { active, limit } => vec![
                P::Main,
                part(
                    D::LicenseInstanceCounts,
                    vec![
                        ("active", IssueParam::Count(u64::from(*active))),
                        ("limit", IssueParam::Count(u64::from(*limit))),
                    ],
                ),
            ],
            Self::LicenseServerSilent {
                last_check_in_at,
                server_version,
                last_seen_ip,
                lockout_at,
            } => {
                let mut params = vec![("date", date(last_check_in_at))];
                if let Some(version) = server_version {
                    params.push(("version", text(version.to_string())));
                }
                if let Some(ip) = last_seen_ip {
                    params.push(("ip", text(ip.to_string())));
                }
                params.push(("lockout", date(lockout_at)));
                let detail = match (server_version, last_seen_ip) {
                    (Some(_), Some(_)) => D::ServerLastCheckInVersionIp,
                    (Some(_), None) => D::ServerLastCheckInVersion,
                    (None, Some(_)) => D::ServerLastCheckInIp,
                    (None, None) => D::ServerLastCheckIn,
                };
                vec![P::Main, part(detail, params)]
            }
            Self::AirGappedKeyExpiring { valid_through } => vec![
                P::Main,
                part(D::AirGappedKeyEnds, vec![("date", date(valid_through))]),
            ],
            // The versions say all the description does, so they replace it.
            Self::UpgradeAvailable {
                server_version,
                version,
                ..
            } => vec![part(
                D::UpgradeAvailableVersions,
                vec![
                    ("latest", text(version.to_string())),
                    ("current", text(server_version.to_string())),
                ],
            )],
            Self::EmailDeliveryFailing { error, .. } => {
                std::iter::once(P::Main)
                    .chain(error.as_deref().map(|error| {
                        part(D::EmailError, vec![("error", text(as_sentence(error)))])
                    }))
                    .collect()
            }
            Self::PublicUrlNotSet { public_url, .. } => vec![
                P::Main,
                part(
                    D::PublicUrlPointsAt,
                    vec![("url", text(public_url.clone()))],
                ),
            ],
            Self::UncoveredIntegration { .. }
            | Self::TargetlessCredential { .. }
            | Self::SiteWithoutDaemon { .. }
            | Self::RunWarnings { .. }
            | Self::BillingPastDue { .. }
            | Self::DefaultDatabasePassword { .. }
            | Self::InsecureSessionCookies { .. }
            | Self::ClientIpSourceNotSet { .. } => vec![P::Main],
        }
    }

    /// What the Issue says, in English: its [`Self::sentence_parts`], joined.
    pub fn sentence(&self) -> String {
        let issue_type = IssueDiscriminants::from(self);
        self.sentence_parts()
            .into_iter()
            .map(|part| match part {
                IssueSentencePart::Main => self
                    .driver()
                    .and_then(|d| d.issue_sentence())
                    .unwrap_or_else(|| issue_type.description())
                    .to_string(),
                IssueSentencePart::TypeDescription => issue_type.description().to_string(),
                IssueSentencePart::Detail { detail, params } => fill(detail.name(), &params),
                IssueSentencePart::Reported { text } => text,
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}
