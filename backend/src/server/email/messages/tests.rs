use super::*;
use crate::server::billing::plans::{
    get_enterprise_plan, get_self_hosted_plus_plan, get_self_hosted_standard_plan,
};
use crate::server::billing::types::base::UpcomingInvoice;
use crate::server::digest::payload::{
    AffectedHostCard, DiscoveryDigestPayload, EntityFreshness, HostSummary, InterfaceSummary,
    ServiceSummary,
};
use crate::server::email::dispatch::LimitResource;
use crate::server::license::types::LicenseKeyType;
use crate::server::shared::entities::EntityDiscriminants;
use crate::server::shared::events::types::TrialExtensionSource;
use crate::server::sites::r#impl::DEFAULT_STALE_AFTER_HOURS;
use crate::tests::plan_choice::pro;
use chrono::TimeZone;
use uuid::Uuid;

use crate::server::license::install_artifacts::{
    InstallPrerequisite, InstallPurpose, InstallRequirement,
};

const COMPOSE_REQUIREMENT: InstallRequirement = InstallRequirement {
    prerequisite: InstallPrerequisite::DockerCompose,
    purpose: InstallPurpose::ServerContainers,
};

fn date(year: i32, month: u32, day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap()
}

fn exact(plan: BillingPlan, bills_by_invoice: bool, bills_at: DateTime<Utc>) -> ComingCharge {
    ComingCharge {
        upcoming: Some(UpcomingInvoice {
            amount_cents: 10_750,
            currency: "usd".to_string(),
            bills_at,
        }),
        ..at_plan_price(plan, bills_by_invoice, bills_at)
    }
}

fn at_plan_price(
    plan: BillingPlan,
    bills_by_invoice: bool,
    expected_at: DateTime<Utc>,
) -> ComingCharge {
    ComingCharge {
        plan,
        bills_by_invoice,
        expected_at,
        upcoming: None,
    }
}

/// A cloud plan, one priced by hand, and a license plan in each state of its key.
fn converting_plans() -> Vec<(BillingPlan, Option<ConvertingLicense>)> {
    vec![
        (pro(), None),
        (get_enterprise_plan(), None),
        (
            get_self_hosted_standard_plan(),
            Some(ConvertingLicense::NoServerYet),
        ),
        (
            get_self_hosted_standard_plan(),
            Some(ConvertingLicense::Online),
        ),
        (
            get_self_hosted_plus_plan(),
            Some(ConvertingLicense::AirGapped),
        ),
    ]
}

/// Every setup item and Issue type has a rendered tile for its icon on its color, so no row
/// in a digest goes without one. Run `make generate-fixtures` when this fails.
#[test]
fn every_setup_item_and_issue_type_has_a_tile() {
    use crate::server::{issues::types::IssueDiscriminants, setup::types::SetupItemDiscriminants};
    use strum::IntoEnumIterator;
    let missing: Vec<String> = SetupItemDiscriminants::iter()
        .map(|t| (t.icon(), t.color()))
        .chain(IssueDiscriminants::iter().map(|t| (t.icon(), t.color())))
        .filter(|(icon, color)| InlineImage::tile(*icon, *color).is_none())
        .map(|(icon, color)| format!("{icon} on {color}"))
        .collect();
    assert!(missing.is_empty(), "no tile for {missing:?}");
}

/// True if `s` still contains a `{snake_case}` placeholder — i.e. an
/// unsubstituted template variable (`{plan_name}`, `{base_url}`, `{utm}`,
/// …). Email HTML uses inline styles, so a `{` followed by a lowercase /
/// underscore identifier then `}` can only be a leftover token.
fn has_placeholder(s: &str) -> bool {
    let bytes = s.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b != b'{' {
            continue;
        }
        let mut j = i + 1;
        while j < bytes.len() && (bytes[j].is_ascii_lowercase() || bytes[j] == b'_') {
            j += 1;
        }
        if j > i + 1 && bytes.get(j) == Some(&b'}') {
            return true;
        }
    }
    false
}

/// Render an email end-to-end and assert it is fully substituted: a
/// non-empty subject + HTML with no leftover `{token}` placeholders. This
/// is real coverage against forgetting a `.replace(...)`, not a stub impl.
fn assert_fully_rendered(name: &str, email: &dyn Email) {
    let subject = email.subject();
    assert!(!subject.is_empty(), "{name}: empty subject");
    assert!(
        !has_placeholder(&subject),
        "{name}: leftover placeholder in subject: {subject}"
    );
    for self_hosted in [false, true] {
        let html = email.render_html("https://app.example.test", self_hosted);
        assert!(!html.is_empty(), "{name}: empty html");
        assert!(
            !has_placeholder(&html),
            "{name}: leftover placeholder in html (self_hosted={self_hosted})"
        );
    }
}

/// What the samples below hold wherever an email shows text a person or another service supplied.
const UNTRUSTED: &str = "<img src=x onerror=alert(1)>";

#[test]
fn no_email_renders_supplied_text_as_markup() {
    for_each_email(|name, email| {
        let html = email.render_html("https://app.example.test", false);
        assert!(!html.contains(UNTRUSTED), "{name}");
    });
}

/// The tests that visit every email are only as good as the list they visit.
#[test]
fn every_email_is_in_the_list() {
    let messages = concat!(env!("CARGO_MANIFEST_DIR"), "/src/server/email/messages");
    let samples = include_str!("tests.rs");
    for file in std::fs::read_dir(messages).unwrap() {
        let path = file.unwrap().path();
        if path.ends_with("tests.rs") {
            continue;
        }
        assert!(
            path.is_file(),
            "{} is a folder: read it too",
            path.display()
        );
        let source = std::fs::read_to_string(&path).unwrap();
        for (_, implementor) in source
            .lines()
            .filter(|line| line.starts_with("impl"))
            .filter_map(|line| line.split_once(" Email for "))
        {
            let email = implementor.split(['<', ' ']).next().unwrap();
            let sampled = samples.contains(&format!("&{email} {{"))
                || samples.contains(&format!("&{email})"));
            assert!(sampled, "for_each_email has no {email}");
        }
    }
}

#[test]
fn every_email_fully_renders() {
    for_each_email(assert_fully_rendered);
}

/// Every logo an email shows, header and footer included, is a `cid:` reference to an image
/// the message carries, and the message carries no image the HTML doesn't show. Release-notes
/// screenshots are the one remote image, and they aren't logos.
#[test]
fn every_email_embeds_its_logos() {
    for_each_email(|name, email| {
        let html = email.render_html("https://app.example.test", false);
        let srcs: Vec<&str> = html
            .split("<img ")
            .skip(1)
            .filter_map(|rest| rest.split('>').next())
            .map(|tag| {
                tag.split("src=\"")
                    .nth(1)
                    .and_then(|rest| rest.split('"').next())
                    .unwrap_or("")
            })
            .collect();
        let cids: Vec<&str> = srcs
            .iter()
            .filter_map(|src| src.strip_prefix("cid:"))
            .collect();
        let remote: Vec<&&str> = srcs
            .iter()
            .filter(|src| !src.starts_with("cid:"))
            .filter(|src| !src.starts_with("https://scanopy.net/changelog/"))
            .collect();
        assert!(remote.is_empty(), "{name}: remote images {remote:?}");

        let carried: Vec<String> = email
            .inline_images()
            .into_iter()
            .map(|i| i.content_id)
            .collect();
        for cid in &cids {
            assert!(
                carried.iter().any(|c| c == cid),
                "{name}: no part for {cid}"
            );
        }
        for c in &carried {
            assert!(
                cids.contains(&c.as_str()),
                "{name}: {c} is carried but not shown"
            );
        }
        for (logo, size) in CHROME_LOGOS {
            let cid = InlineImage::logo(logo, size).unwrap().content_id;
            assert!(cids.contains(&cid.as_str()), "{name}: no {cid}");
        }
    });
}

/// Visit every email (every distinct variant) once, with a name for
/// failure messages.
fn for_each_email(mut f: impl FnMut(&str, &dyn Email)) {
    f(
        "password_reset",
        &PasswordReset {
            url: "https://app.example.test",
            token: "reset-token",
        },
    );
    f(
        "verification",
        &Verification {
            url: "https://app.example.test",
            token: "verify-token",
        },
    );
    f(
        "password_changed",
        &PasswordChanged {
            timestamp: "2026-01-01 00:00 UTC",
        },
    );
    f(
        "oidc_linked",
        &OidcLinked {
            provider_name: UNTRUSTED,
        },
    );
    f(
        "oidc_unlinked",
        &OidcUnlinked {
            provider_name: UNTRUSTED,
        },
    );
    f(
        "email_changed_old",
        &EmailChangedOld {
            new_email: UNTRUSTED,
        },
    );
    f(
        "invite",
        &Invite {
            url: "https://app.example.test/invite/abc",
            inviter: UNTRUSTED,
        },
    );
    f(
        "install_command",
        &InstallCommand {
            steps: install_command::InstallSteps {
                install: "curl … | sh".to_string(),
                ..Default::default()
            },
            target: install_command::InstallTarget::Daemon,
        },
    );
    f(
        "server_install_command",
        &InstallCommand {
            steps: install_command::InstallSteps {
                install_requires: &[COMPOSE_REQUIREMENT],
                install: "mkdir -p scanopy && cd scanopy\nSCANOPY_SMTP_PASSWORD=<SMTP_PASSWORD>"
                    .to_string(),
                ..Default::default()
            },
            target: install_command::InstallTarget::Server {
                method: crate::server::license::install_artifacts::InstallMethod::Compose,
                os: crate::server::license::install_artifacts::ServerOs::Linux,
            },
        },
    );
    f(
        "server_install_command_air_gapped",
        &InstallCommand {
            steps: install_command::InstallSteps {
                download: Some("scanopy server download --license-key 'key'".to_string()),
                remove_download: Some("rm -rf scanopy".to_string()),
                install: "sudo ./scanopy server install".to_string(),
                ..Default::default()
            },
            target: install_command::InstallTarget::Server {
                method: crate::server::license::install_artifacts::InstallMethod::Compose,
                os: crate::server::license::install_artifacts::ServerOs::Linux,
            },
        },
    );
    let chip = |label: &str, entity| IssueChip {
        label: label.to_string(),
        entity,
        id: Uuid::nil(),
    };
    let issue_lines = [
        IssueLine {
            name: "Scan didn't finish".to_string(),
            about: Some("Office LAN on daemon-1".to_string()),
            sentence: "The daemon reported an error and stopped the scan.".to_string(),
            deadline: None,
            priority: crate::server::issues::types::IssuePriority::Critical,
            category: crate::server::issues::types::IssueCategory::Daemons,
            chips: vec![
                chip(UNTRUSTED, EntityDiscriminants::Discovery),
                chip("daemon-1", EntityDiscriminants::Daemon),
            ],
            action: "Run scan again".to_string(),
            link: links::APP_ISSUES.to_string(),
            tile: InlineImage::tile(Icon::Radar, Color::Green),
        },
        IssueLine {
            name: "Daemon needs attention".to_string(),
            about: Some("daemon-2 on Home (Deprecated)".to_string()),
            sentence:
                "The daemon's release is deprecated and stops being supported on its sunset date."
                    .to_string(),
            deadline: Some(crate::server::shared::clock::now() + chrono::Duration::days(30)),
            priority: crate::server::issues::types::IssuePriority::Deadline,
            category: crate::server::issues::types::IssueCategory::Daemons,
            chips: vec![
                chip("daemon-2", EntityDiscriminants::Daemon),
                chip(UNTRUSTED, EntityDiscriminants::Site),
            ],
            action: "Upgrade daemon".to_string(),
            link: links::APP_ISSUES.to_string(),
            tile: InlineImage::tile(Icon::SatelliteDish, Color::Green),
        },
    ];
    f(
        "issue_alert_one",
        &IssueAlert {
            issues: &issue_lines[..1],
        },
    );
    f(
        "issue_alert_many",
        &IssueAlert {
            issues: &issue_lines,
        },
    );
    f(
        "issue_digest",
        &IssueDigest {
            attention: &[],
            issues: &issue_lines,
        },
    );
    f(
        "issue_digest_with_alert",
        &IssueDigest {
            attention: &issue_lines[..1],
            issues: &issue_lines[1..],
        },
    );
    let setup_steps = [
        SetupLine {
            name: "Install a daemon",
            description: "The daemon scans your network and reports what it finds.",
            action: "Install a daemon",
            link: links::app_path("?modal=create-daemon#daemons"),
            tile: InlineImage::tile(Icon::SatelliteDish, Color::Green),
        },
        SetupLine {
            name: "Run your first scan",
            description: "Your daemon is connected. Its first scan maps your network.",
            action: "Run a discovery",
            link: links::app_path("#discovery-scans"),
            tile: InlineImage::tile(Icon::Radar, Color::Green),
        },
    ];
    f(
        "setup_digest",
        &SetupDigest {
            steps: &setup_steps,
            steps_left: 5,
            license_server: false,
        },
    );
    f(
        "setup_digest_license_server",
        &SetupDigest {
            steps: &setup_steps[..1],
            steps_left: 1,
            license_server: true,
        },
    );
    f("organization_deleted", &OrganizationDeleted);
    for final_notice in [false, true] {
        f(
            "inactive_organization_notice",
            &InactiveOrganizationNotice {
                organization_name: UNTRUSTED,
                deletion_date: "March 1, 2029",
                final_notice,
            },
        );
    }
    f(
        "inactive_organization_deleted",
        &InactiveOrganizationDeleted {
            organization_name: UNTRUSTED,
        },
    );
    f(
        "trial_started",
        &TrialStarted {
            plan: pro(),
            trial_days: 14,
        },
    );
    for bills_by_invoice in [false, true] {
        for (plan, license) in converting_plans() {
            f(
                "trial_converting",
                &TrialConverting {
                    charge: at_plan_price(plan, bills_by_invoice, date(2027, 1, 5)),
                    can_extend: true,
                    license,
                },
            );
        }
    }
    f(
        "trial_ending_no_payment",
        &TrialEnding {
            plan: pro(),
            hosts_count: 12,
            sites_count: 3,
            daemons_count: 2,
            services_count: 20,
            days_into_trial: 11,
            can_extend: true,
        },
    );
    f("trial_expired", &TrialExpired { plan: pro() });
    for source in [TrialExtensionSource::User, TrialExtensionSource::Staff] {
        for end in [
            ExtendedTrialEnd::Converts {
                bills_by_invoice: false,
            },
            ExtendedTrialEnd::Converts {
                bills_by_invoice: true,
            },
            ExtendedTrialEnd::NoPaymentMethod,
            ExtendedTrialEnd::CancellationScheduled,
        ] {
            for (plan, key_stops_at) in [
                (pro(), None),
                (get_self_hosted_plus_plan(), Some(date(2027, 3, 15))),
                (get_self_hosted_plus_plan(), None),
            ] {
                f(
                    &format!(
                        "trial_extended_{source}_{end:?}_{}_{key_stops_at:?}",
                        plan.name()
                    ),
                    &TrialExtended {
                        source,
                        plan,
                        days_added: 7,
                        new_trial_end: date(2027, 3, 1),
                        end,
                        key_stops_at,
                    },
                );
            }
        }
    }
    f("trial_converted", &TrialConverted { plan: pro() });
    f(
        "plan_changed",
        &PlanChanged {
            plan: pro(),
            ended_license: None,
        },
    );
    f(
        "plan_changed_from_self_hosted",
        &PlanChanged {
            plan: pro(),
            ended_license: Some(LicenseKeyType::Online),
        },
    );
    f(
        "plan_changed_from_self_hosted_airgapped",
        &PlanChanged {
            plan: pro(),
            ended_license: Some(LicenseKeyType::Offline),
        },
    );
    f(
        "subscription_cancelled",
        &SubscriptionCancelled {
            period_end_date: "January 1, 2026",
        },
    );
    f("payment_method_added", &PaymentMethodAdded);
    f("payment_method_removed", &PaymentMethodRemoved);
    f(
        "payment_recovered",
        &PaymentRecovered {
            plan: pro(),
            invoice_id: "in_123",
            amount_cents: 1499,
        },
    );
    f("payment_failed", &PaymentFailed);
    f(
        "payment_action_required",
        &PaymentActionRequired {
            cta_href: "https://billing.example.test/invoice/abc",
        },
    );
    f(
        "invoice_issued_with_po",
        &InvoiceIssued {
            plan: get_self_hosted_standard_plan(),
            amount_cents: 400_000,
            currency: "usd",
            invoice_id: "in_123",
            due_date: Some(date(2026, 10, 18)),
            po_number: Some(UNTRUSTED),
            cta_href: "https://billing.example.test/invoice/abc",
        },
    );
    f(
        "invoice_issued",
        &InvoiceIssued {
            plan: get_self_hosted_standard_plan(),
            amount_cents: 400_000,
            currency: "usd",
            invoice_id: "in_123",
            due_date: Some(date(2026, 10, 18)),
            po_number: None,
            cta_href: "https://billing.example.test/invoice/abc",
        },
    );
    f(
        "invoice_finalization_failed",
        &InvoiceFinalizationFailed {
            plan: get_self_hosted_standard_plan(),
            reason: UNTRUSTED,
        },
    );
    f(
        "invoice_credited",
        &InvoiceCredited {
            plan: get_self_hosted_standard_plan(),
            credit_cents: 199_998,
            currency: "usd",
            invoice_id: "in_123",
        },
    );
    f(
        "invoice_overdue_with_po",
        &InvoiceOverdue {
            plan: get_self_hosted_standard_plan(),
            amount_cents: 400_000,
            currency: "usd",
            invoice_id: "in_123",
            due_date: Some(date(2026, 10, 18)),
            key_stops_at: Some(date(2026, 11, 17)),
            po_number: Some(UNTRUSTED),
            cta_href: "https://billing.example.test/invoice/abc",
        },
    );
    f(
        "invoice_overdue",
        &InvoiceOverdue {
            plan: get_self_hosted_standard_plan(),
            amount_cents: 400_000,
            currency: "usd",
            invoice_id: "in_123",
            due_date: Some(date(2026, 10, 18)),
            key_stops_at: Some(date(2026, 11, 17)),
            po_number: None,
            cta_href: "https://billing.example.test/invoice/abc",
        },
    );
    f(
        "invoice_overdue_no_date",
        &InvoiceOverdue {
            plan: get_self_hosted_standard_plan(),
            amount_cents: 400_000,
            currency: "usd",
            invoice_id: "in_123",
            due_date: Some(date(2026, 10, 18)),
            key_stops_at: None,
            po_number: None,
            cta_href: "https://billing.example.test/invoice/abc",
        },
    );
    f(
        "airgap_renewal_no_date",
        &AirgapRenewal {
            plan: get_self_hosted_plus_plan(),
            current_key_stops_at: None,
            renewed_through: "October 1, 2027",
        },
    );
    f(
        "self_hosted_trial_ending_no_date",
        &SelfHostedTrialEnding {
            plan: get_self_hosted_standard_plan(),
            key_stops_at: None,
            can_extend: false,
            server_connected: true,
            air_gapped: false,
            quote_pending: false,
        },
    );
    f(
        "cancellation_initiated",
        &CancellationInitiated {
            period_end: "January 1, 2026",
            key_stops_at: None,
        },
    );
    f(
        "cancellation_initiated_self_hosted",
        &CancellationInitiated {
            period_end: "January 1, 2026",
            key_stops_at: Some(date(2026, 1, 15)),
        },
    );
    f("subscription_reactivated", &SubscriptionReactivated);
    f(
        "subscription_paused",
        &SubscriptionPaused {
            resumes_at: "July 1, 2026",
        },
    );
    f("subscription_resumed", &SubscriptionResumed);
    f(
        "checkout_completed",
        &CheckoutCompleted {
            plan: pro(),
            renews_at: Some(date(2027, 1, 5)),
        },
    );
    f(
        "self_hosted_welcome_trial",
        &SelfHostedWelcome {
            plan: get_self_hosted_standard_plan(),
            start: LicenseStart::Trial { days: 14 },
        },
    );
    f(
        "self_hosted_welcome_onboarding_call",
        &SelfHostedWelcome {
            plan: get_self_hosted_plus_plan(),
            start: LicenseStart::Paid {
                renews_at: Some(date(2027, 1, 5)),
            },
        },
    );
    f(
        "self_hosted_welcome_trial_continues",
        &SelfHostedWelcome {
            plan: get_self_hosted_plus_plan(),
            start: LicenseStart::TrialContinues {
                ends_at: Some(date(2026, 10, 1)),
            },
        },
    );
    f(
        "airgap_renewal",
        &AirgapRenewal {
            plan: get_self_hosted_plus_plan(),
            current_key_stops_at: Some(date(2026, 10, 15)),
            renewed_through: "October 1, 2027",
        },
    );
    f(
        "airgap_expiring",
        &AirgapExpiring {
            plan: get_self_hosted_plus_plan(),
            paid_through: date(2026, 10, 1),
            renewal: Some(exact(get_self_hosted_plus_plan(), false, date(2026, 10, 1))),
        },
    );
    f(
        "airgap_expiring_invoice",
        &AirgapExpiring {
            plan: get_self_hosted_plus_plan(),
            paid_through: date(2026, 10, 1),
            renewal: Some(at_plan_price(
                get_self_hosted_plus_plan(),
                true,
                date(2026, 10, 1),
            )),
        },
    );
    f(
        "airgap_expiring_no_renewal",
        &AirgapExpiring {
            plan: get_self_hosted_plus_plan(),
            paid_through: date(2026, 10, 1),
            renewal: None,
        },
    );
    f(
        "annual_renewal_reminder",
        &AnnualRenewalReminder {
            charge: exact(get_self_hosted_standard_plan(), false, date(2026, 10, 1)),
        },
    );
    f(
        "self_hosted_payment_failed_airgapped",
        &SelfHostedPaymentFailed {
            key_end: Some(KeyEnd::WorksUntil(date(2026, 10, 1))),
            air_gapped: true,
        },
    );
    f(
        "self_hosted_payment_failed_online",
        &SelfHostedPaymentFailed {
            key_end: Some(KeyEnd::WorksUntil(date(2026, 10, 1))),
            air_gapped: false,
        },
    );
    f(
        "self_hosted_payment_failed_stopped",
        &SelfHostedPaymentFailed {
            key_end: Some(KeyEnd::StoppedOn(date(2026, 10, 1))),
            air_gapped: false,
        },
    );
    f(
        "self_hosted_trial_ending_no_payment",
        &SelfHostedTrialEnding {
            plan: get_self_hosted_standard_plan(),
            key_stops_at: Some(date(2026, 10, 8)),
            can_extend: true,
            server_connected: true,
            air_gapped: false,
            quote_pending: false,
        },
    );
    f(
        "self_hosted_trial_ending_no_server",
        &SelfHostedTrialEnding {
            plan: get_self_hosted_standard_plan(),
            key_stops_at: Some(date(2026, 10, 8)),
            can_extend: true,
            server_connected: false,
            air_gapped: false,
            quote_pending: false,
        },
    );
    f(
        "self_hosted_license_ended_trial",
        &SelfHostedLicenseEnded {
            plan: get_self_hosted_standard_plan(),
            was_trial: true,
            air_gapped: false,
            key_end: Some(KeyEnd::WorksUntil(date(2026, 3, 22))),
            defaulted: false,
            server_connected: true,
        },
    );
    f(
        "self_hosted_license_ended_trial_no_server",
        &SelfHostedLicenseEnded {
            plan: get_self_hosted_standard_plan(),
            was_trial: true,
            air_gapped: false,
            key_end: Some(KeyEnd::WorksUntil(date(2026, 3, 22))),
            defaulted: false,
            server_connected: false,
        },
    );
    f(
        "self_hosted_license_ended_cancelled_online",
        &SelfHostedLicenseEnded {
            plan: get_self_hosted_plus_plan(),
            was_trial: false,
            air_gapped: false,
            key_end: Some(KeyEnd::WorksUntil(date(2026, 3, 22))),
            defaulted: false,
            server_connected: true,
        },
    );
    for (name, key_end) in [
        ("stopped", Some(KeyEnd::StoppedOn(date(2026, 3, 22)))),
        ("no_date", None),
    ] {
        f(
            &format!("self_hosted_license_ended_{name}"),
            &SelfHostedLicenseEnded {
                plan: get_self_hosted_plus_plan(),
                was_trial: false,
                air_gapped: false,
                key_end,
                defaulted: false,
                server_connected: true,
            },
        );
        f(
            &format!("self_hosted_payment_failed_{name}_airgapped"),
            &SelfHostedPaymentFailed {
                key_end,
                air_gapped: true,
            },
        );
    }
    f(
        "self_hosted_license_ended_cancelled_airgapped",
        &SelfHostedLicenseEnded {
            plan: get_self_hosted_plus_plan(),
            was_trial: false,
            air_gapped: true,
            key_end: Some(KeyEnd::WorksUntil(date(2026, 3, 22))),
            defaulted: false,
            server_connected: true,
        },
    );
    f(
        "self_hosted_license_ended_defaulted",
        &SelfHostedLicenseEnded {
            plan: get_self_hosted_standard_plan(),
            was_trial: false,
            air_gapped: false,
            key_end: Some(KeyEnd::WorksUntil(date(2026, 3, 22))),
            defaulted: true,
            server_connected: true,
        },
    );
    f(
        "self_hosted_license_resumed_online",
        &SelfHostedLicenseResumed {
            plan: get_self_hosted_standard_plan(),
            resumes_through: "March 22, 2027",
            air_gapped: false,
        },
    );
    f(
        "self_hosted_license_resumed_airgapped",
        &SelfHostedLicenseResumed {
            plan: get_self_hosted_plus_plan(),
            resumes_through: "March 22, 2027",
            air_gapped: true,
        },
    );
    f(
        "self_hosted_plan_changed_online",
        &SelfHostedPlanChanged {
            plan: get_self_hosted_plus_plan(),
            air_gapped: false,
        },
    );
    f(
        "self_hosted_plan_changed_airgapped",
        &SelfHostedPlanChanged {
            plan: get_self_hosted_plus_plan(),
            air_gapped: true,
        },
    );
    f(
        "usage_summary_attached",
        &UsageSummary {
            period: "Dec 1, 2025 – Jan 1, 2026",
            invoice_date: date(2026, 1, 1),
            paid_outside_stripe: false,
            total_cents: 1499,
            currency: "usd",
            invoice_id: "in_123",
            next_charge_at: Some(date(2026, 2, 1)),
            attachment: Some(EmailAttachment {
                filename: "scanopy-invoice-in_123.pdf".to_string(),
                content_type: "application/pdf".to_string(),
                bytes: vec![0x25, 0x50, 0x44, 0x46],
            }),
            hosted_invoice_url: None,
        },
    );
    f(
        "usage_summary_paid_by_hand",
        &UsageSummary {
            period: "Dec 1, 2025 – Jan 1, 2026",
            invoice_date: date(2026, 1, 1),
            paid_outside_stripe: true,
            total_cents: 1499,
            currency: "usd",
            invoice_id: "in_123",
            next_charge_at: None,
            attachment: None,
            hosted_invoice_url: None,
        },
    );
    f(
        "usage_summary_hosted_link",
        &UsageSummary {
            period: "Dec 1, 2025 – Jan 1, 2026",
            invoice_date: date(2026, 1, 1),
            paid_outside_stripe: false,
            total_cents: 1499,
            currency: "usd",
            invoice_id: "in_123",
            next_charge_at: Some(date(2026, 2, 1)),
            attachment: None,
            hosted_invoice_url: Some("https://billing.example.test/invoice/abc"),
        },
    );
    f(
        "plan_limit_approaching_overage",
        &PlanLimitApproaching {
            first_name: Some(UNTRUSTED),
            resource: LimitResource::Hosts,
            current_count: 8,
            limit: 10,
            plan: pro(),
            has_overage: true,
        },
    );
    f(
        "plan_limit_approaching_no_overage",
        &PlanLimitApproaching {
            first_name: None,
            resource: LimitResource::Hosts,
            current_count: 8,
            limit: 10,
            plan: pro(),
            has_overage: false,
        },
    );
    f(
        "plan_limit_reached_overage",
        &PlanLimitReached {
            first_name: Some(UNTRUSTED),
            resource: LimitResource::Hosts,
            current_count: 10,
            limit: 10,
            plan: pro(),
            has_overage: true,
        },
    );
    f(
        "plan_limit_reached_no_overage",
        &PlanLimitReached {
            first_name: Some(UNTRUSTED),
            resource: LimitResource::Hosts,
            current_count: 10,
            limit: 10,
            plan: pro(),
            has_overage: false,
        },
    );
    let note = crate::server::release_notes::catalog::ReleaseNote::parse(
        "---\nversion: 0.18.0\ndate: 2026-10-11\ntitle: 'Faster discovery'\nemail: true\n---\n\n- Fix a thing\n\n![The discovery view](https://scanopy.net/changelog/v0.18.0/discovery.png)\n",
    )
    .unwrap();
    f("release_notes", &ReleaseNotes { note: &note });
    f(
        "licensed_server_upgrade",
        &LicensedServerUpgrade { note: &note },
    );

    let payload = DiscoveryDigestPayload {
        session_id: Uuid::nil(),
        site_id: Uuid::nil(),
        site_name: UNTRUSTED.to_string(),
        started_at: crate::server::shared::clock::now(),
        finished_at: crate::server::shared::clock::now(),
        stale_after_hours: DEFAULT_STALE_AFTER_HOURS,
        subnets_scanned: vec![],
        hosts_added: vec![untrusted_host()],
        hosts_stale: vec![],
        hosts_changed: vec![],
        vlans_added: vec![vlan(10, UNTRUSTED)],
        vlans_stale: vec![vlan(20, UNTRUSTED), vlan(30, "Lab")],
        recipients: vec![],
        discovery_id: Some(Uuid::nil()),
    };
    f(
        "discovery_digest",
        &DiscoveryDigest {
            payload: &payload,
            base_url: "https://app.example.test",
        },
    );

    let (_, terms) =
        crate::server::release_notes::terms::tests::terms_file("2026-12-01", "2026-10-20");
    let update = crate::server::release_notes::terms::TermsUpdate::parse(&terms).unwrap();
    f("terms_update", &TermsUpdate { update: &update });
}

/// A new host whose every name came from the device.
fn untrusted_host() -> AffectedHostCard {
    let host_id = Uuid::nil();
    AffectedHostCard {
        host: HostSummary {
            id: host_id,
            label: UNTRUSTED.to_string(),
        },
        status: EntityFreshness::New,
        services: vec![ServiceSummary {
            id: Uuid::nil(),
            host_id,
            name: UNTRUSTED.to_string(),
            is_container: false,
            logo: None,
            status: EntityFreshness::New,
            is_fresh: true,
        }],
        ip_addresses: vec![],
        interfaces: vec![InterfaceSummary {
            id: Uuid::nil(),
            host_id,
            label: UNTRUSTED.to_string(),
            status: EntityFreshness::New,
            is_fresh: true,
        }],
        ports: vec![],
    }
}

fn vlan(vlan_number: u16, name: &str) -> crate::server::digest::payload::VlanSummary {
    crate::server::digest::payload::VlanSummary {
        id: Uuid::nil(),
        vlan_number,
        name: name.to_string(),
    }
}

/// Every email has a preview line of its own: the first text inside `<body>`, escaped, in a
/// preheader no client displays, and the first line of the plain text.
#[test]
fn every_email_has_its_own_preview_line() {
    for_each_email(|name, email| {
        let preview = email.preview();
        assert!(!preview.trim().is_empty(), "{name}: empty preview");
        assert_ne!(
            preview,
            email.subject(),
            "{name}: preview repeats the subject"
        );

        let html = email.render_html("https://app.example.test", false);
        let after_body = html
            .split_once("<body")
            .and_then(|(_, rest)| rest.split_once('>'))
            .map(|(_, rest)| rest)
            .unwrap_or_else(|| panic!("{name}: no <body>"));
        let (preheader_tag, preheader_text) = after_body
            .split_once('>')
            .unwrap_or_else(|| panic!("{name}: nothing after <body>"));
        assert!(
            preheader_tag.starts_with("<div ")
                && preheader_tag.contains("display: none")
                && preheader_tag.contains("mso-hide: all"),
            "{name}: the first element in <body> is not the hidden preheader: {preheader_tag}"
        );
        assert!(
            preheader_text.starts_with(&format!("{}&#847;", compose::html_escape(&preview))),
            "{name}: the preheader does not open with the escaped preview"
        );

        let text = email.render_text("https://app.example.test", false);
        assert_eq!(
            text.lines().next(),
            Some(preview.as_str()),
            "{name}: the plain text does not open with the preview"
        );
        assert!(
            !text.contains("&#847;"),
            "{name}: the plain text carries the preheader filler"
        );
        // Gmail continues the inbox snippet past the preview line, so the next text it reaches
        // must be the email's own words, not layout-table borders.
        assert!(
            !text.contains('─') && !text.contains('│'),
            "{name}: the plain text draws layout-table borders"
        );
    });
}

/// The footer's sender-identification block is gated on deployment type,
/// and every email carries the Manage Preferences deep link.
#[test]
fn footer_gates_on_deployment() {
    let cloud = PaymentFailed.render_html("https://app.example.test", false);
    let self_hosted = PaymentFailed.render_html("https://app.example.test", true);

    // Cloud: Scanopy LLC is the sender, so disclose the LLC + postal address.
    assert!(cloud.contains("Scanopy LLC. All rights reserved."));
    assert!(cloud.contains("418 Broadway Ste N, Albany, NY 12207"));

    // Self-hosted: operator is the sender — no LLC/address disclosure.
    assert!(!self_hosted.contains("Scanopy LLC"));
    assert!(!self_hosted.contains("418 Broadway"));
    assert!(self_hosted.contains("Scanopy</p>"));

    // Both: Manage Preferences deep link to Settings → Email.
    for html in [&cloud, &self_hosted] {
        assert!(html.contains("Manage email preferences"));
        assert!(html.contains("/?modal=settings&tab=email&utm_source=email"));
    }
}

/// Both trial-ending emails offer the self-serve extension only while the
/// org has it to use.
#[test]
fn trial_ending_emails_offer_the_extension_only_when_unused() {
    let offer = trial_extension_offer();
    for can_extend in [true, false] {
        let cloud = TrialEnding {
            plan: pro(),
            hosts_count: 0,
            sites_count: 0,
            daemons_count: 0,
            services_count: 0,
            days_into_trial: 11,
            can_extend,
        };
        let self_hosted = SelfHostedTrialEnding {
            plan: get_self_hosted_standard_plan(),
            key_stops_at: Some(date(2026, 10, 8)),
            can_extend,
            server_connected: true,
            air_gapped: false,
            quote_pending: false,
        };
        for email in [&cloud as &dyn Email, &self_hosted] {
            assert_eq!(email.body_html().contains(&offer), can_extend);
        }
    }
}

/// An org whose key never reached a server is sent to the server setup, and is told nothing
/// about a server going read-only on a date. One that connected keeps the key's end date.
#[test]
fn license_emails_send_an_org_with_no_server_to_the_setup() {
    for server_connected in [true, false] {
        let ending = SelfHostedTrialEnding {
            plan: get_self_hosted_standard_plan(),
            key_stops_at: Some(date(2026, 10, 8)),
            can_extend: false,
            server_connected,
            air_gapped: false,
            quote_pending: false,
        }
        .body_html();
        assert_eq!(ending.contains(links::SERVER_SETUP), !server_connected);
        assert_eq!(ending.contains("October 8, 2026"), server_connected);

        let day = date(2026, 3, 22);
        for key_end in [KeyEnd::WorksUntil(day), KeyEnd::StoppedOn(day)] {
            for was_trial in [true, false] {
                let ended = SelfHostedLicenseEnded {
                    plan: get_self_hosted_standard_plan(),
                    was_trial,
                    air_gapped: false,
                    key_end: Some(key_end),
                    defaulted: false,
                    server_connected,
                };
                for text in [ended.preview(), ended.body_html()] {
                    assert_eq!(text.contains("March 22, 2026"), server_connected, "{text}");
                    assert!(server_connected || !text.contains("read-only"), "{text}");
                }
            }
        }
    }
}

/// An org paying by invoice is told its renewal is an invoice, and how long the renewed key runs
/// before it is paid. The card wording names no invoice.
#[test]
fn the_air_gapped_expiry_email_tells_an_invoice_org_to_pay_the_renewal_invoice() {
    let email = |bills_by_invoice| AirgapExpiring {
        plan: get_self_hosted_plus_plan(),
        paid_through: date(2026, 10, 1),
        renewal: Some(exact(
            get_self_hosted_plus_plan(),
            bills_by_invoice,
            date(2026, 10, 1),
        )),
    };
    let invoice = email(true).body_html();
    assert!(
        invoice.contains("We'll send an invoice for $107.50 on October 1, 2026."),
        "{invoice}"
    );
    assert!(
        invoice.contains("it works until 44 days after the invoice's due date"),
        "{invoice}"
    );
    let card = email(false).body_html();
    assert!(!card.contains("invoice"), "{card}");
}

/// The amount and date a billing record holds are the ones the email states, so the record is
/// evidence of what the customer read.
#[test]
fn a_billing_record_states_what_the_email_states() {
    use crate::server::email::service::{format_cents, format_timestamp};
    let mut with_amount = 0;
    for_each_email(|name, email| {
        let Some(EmailRecord::Billing(facts)) = email.record() else {
            return;
        };
        let text = format!(
            "{} {}",
            email.subject(),
            email.render_html("https://app.example.test", false)
        );
        if let Some(cents) = facts.amount_cents.or(facts.plan_price_cents) {
            let amount = format_cents(cents.abs(), facts.currency.as_deref().unwrap());
            assert!(
                text.contains(&amount),
                "{name}: {amount} isn't in the email"
            );
            with_amount += 1;
        }
        if let Some(at) = facts.charge_date {
            let date = format_timestamp(at);
            assert!(text.contains(&date), "{name}: {date} isn't in the email");
        }
    });
    assert!(with_amount > 0);
}

/// Every tag holds only the characters SES accepts, whatever the plan name or version is.
#[test]
fn every_email_sends_tags_ses_accepts() {
    use crate::server::email::transport::ses_message_tags;
    let user = crate::tests::user(&Uuid::nil());
    for_each_email(|name, email| {
        for tag in ses_message_tags(email, Some(&user), Some("cus_123")).split(", ") {
            let (key, value) = tag.split_once('=').unwrap();
            assert!(
                !value.is_empty()
                    && value.len() <= 256
                    && value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "{name}: {key}={value}"
            );
        }
    });
}

/// A legal notice, and only a legal notice, is tagged with its terms version.
#[test]
fn only_legal_notices_are_tagged_with_a_terms_version() {
    use crate::server::email::transport::ses_message_tags;
    let user = crate::tests::user(&Uuid::nil());
    for_each_email(|name, email| {
        let tags = ses_message_tags(email, Some(&user), Some("cus_123"));
        assert_eq!(
            tags.contains("terms_version="),
            email.category() == EmailCategory::Legal,
            "{name}: {tags}"
        );
    });
}

/// An org billed by sent invoice is told an invoice is coming, never that it will be charged.
#[test]
fn notices_of_a_coming_charge_tell_an_invoice_org_about_the_invoice() {
    for bills_by_invoice in [true, false] {
        let converting = TrialConverting {
            charge: exact(pro(), bills_by_invoice, date(2027, 1, 5)),
            can_extend: false,
            license: None,
        };
        let renewal = AnnualRenewalReminder {
            charge: at_plan_price(pro(), bills_by_invoice, date(2027, 1, 5)),
        };
        for email in [&converting as &dyn Email, &renewal] {
            let text = format!("{} {}", email.preview(), email.body_html());
            assert_eq!(text.contains("invoice"), bills_by_invoice, "{text}");
            assert_eq!(text.contains("We'll charge"), !bills_by_invoice, "{text}");
        }
    }
}
