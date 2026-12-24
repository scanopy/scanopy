//! Transactional email messages.
//!
//! Each email lives in its own file as a plain data struct holding that
//! message's template variables, plus an `impl Email`. Adding a new email is:
//! create a file here, define the struct, `impl Email` — no central registry
//! to edit. The transports ([`super::smtp`] / [`super::logging`]) dispatch on
//! `&dyn Email` and never need to know which concrete email they're sending.

mod airgap_expiring;
mod airgap_renewal;
mod annual_renewal_reminder;
mod cancellation_initiated;
mod checkout_completed;
mod components;
mod compose;
mod discovery_digest;
mod email_changed_old;
mod inactive_organization_deleted;
mod inactive_organization_notice;
pub mod install_command;
mod invite;
mod invoice_credited;
mod invoice_finalization_failed;
mod invoice_issued;
mod invoice_overdue;
mod issue_alert;
mod issue_digest;
mod key_end;
mod licensed_server_upgrade;
pub mod links;
mod oidc_linked;
mod oidc_unlinked;
mod organization_deleted;
mod password_changed;
mod password_reset;
mod payment_action_required;
mod payment_failed;
mod payment_method_added;
mod payment_method_removed;
mod payment_recovered;
mod plan_changed;
mod plan_limit_approaching;
mod plan_limit_reached;
mod release_notes;
mod self_hosted_license_ended;
mod self_hosted_license_resumed;
mod self_hosted_payment_failed;
mod self_hosted_plan_changed;
mod self_hosted_trial_ending;
mod self_hosted_welcome;
mod setup_digest;
mod subscription_cancelled;
mod subscription_paused;
mod subscription_reactivated;
mod subscription_resumed;
mod terms_update;
mod trial_converted;
mod trial_converting;
mod trial_ending;
mod trial_expired;
mod trial_extended;
mod trial_started;
mod usage_summary;
mod verification;

use super::logos::{CHROME_LOGOS, LogoSize};
use crate::server::billing::types::base::BillingPlan;
use crate::server::shared::logos::Logo;
use chrono::{DateTime, NaiveDate, Utc};
use strum::{EnumIter, IntoStaticStr};

pub use super::dispatch::{Delivery, ScheduledEmail};

use crate::server::shared::types::{
    Color,
    icon::Icon,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

pub use airgap_expiring::AirgapExpiring;
pub use airgap_renewal::AirgapRenewal;
pub use annual_renewal_reminder::AnnualRenewalReminder;
pub use cancellation_initiated::CancellationInitiated;
pub use checkout_completed::CheckoutCompleted;
#[cfg(test)]
pub(crate) use compose::html_escape;
pub use compose::{
    BILLING_DETAILS_TAGLINE, Body, ComingCharge, Content, price_and_renewal, trial_extension_offer,
};
pub use discovery_digest::DiscoveryDigest;
pub use email_changed_old::EmailChangedOld;
pub use inactive_organization_deleted::InactiveOrganizationDeleted;
pub use inactive_organization_notice::InactiveOrganizationNotice;
pub use install_command::InstallCommand;
pub use invite::Invite;
pub use invoice_credited::InvoiceCredited;
pub use invoice_finalization_failed::InvoiceFinalizationFailed;
pub use invoice_issued::InvoiceIssued;
pub use invoice_overdue::InvoiceOverdue;
pub use issue_alert::{IssueAlert, IssueChip, IssueLine};
pub use issue_digest::IssueDigest;
pub use key_end::KeyEnd;
pub use licensed_server_upgrade::LicensedServerUpgrade;
pub use oidc_linked::OidcLinked;
pub use oidc_unlinked::OidcUnlinked;
pub use organization_deleted::OrganizationDeleted;
pub use password_changed::PasswordChanged;
pub use password_reset::PasswordReset;
pub use payment_action_required::PaymentActionRequired;
pub use payment_failed::PaymentFailed;
pub use payment_method_added::PaymentMethodAdded;
pub use payment_method_removed::PaymentMethodRemoved;
pub use payment_recovered::PaymentRecovered;
pub use plan_changed::PlanChanged;
pub use plan_limit_approaching::PlanLimitApproaching;
pub use plan_limit_reached::PlanLimitReached;
pub use release_notes::ReleaseNotes;
pub use self_hosted_license_ended::SelfHostedLicenseEnded;
pub use self_hosted_license_resumed::SelfHostedLicenseResumed;
pub use self_hosted_payment_failed::SelfHostedPaymentFailed;
pub use self_hosted_plan_changed::SelfHostedPlanChanged;
pub use self_hosted_trial_ending::SelfHostedTrialEnding;
pub use self_hosted_welcome::{LicenseStart, SelfHostedWelcome};
pub use setup_digest::{SetupDigest, SetupLine};
pub use subscription_cancelled::SubscriptionCancelled;
pub use subscription_paused::SubscriptionPaused;
pub use subscription_reactivated::SubscriptionReactivated;
pub use subscription_resumed::SubscriptionResumed;
pub use terms_update::TermsUpdate;
pub use trial_converted::TrialConverted;
pub use trial_converting::{ConvertingLicense, TrialConverting};
pub use trial_ending::TrialEnding;
pub use trial_expired::TrialExpired;
pub use trial_extended::{ExtendedTrialEnd, TrialExtended};
pub use trial_started::TrialStarted;
pub use usage_summary::UsageSummary;
pub use verification::Verification;

/// What an email is about. Each email declares one, and the category decides
/// whether the recipient can pause it, whether an org locked out of this app
/// still gets it, and the tag analytics groups it under.
///
/// A pausable category's id is its `EmailSettings` field name, which is how
/// Settings → Email finds a toggle's metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter, IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum EmailCategory {
    /// Sign-in, verification, and account-security notices.
    Auth,
    /// Account-level lifecycle (e.g. organization deletion).
    Account,
    /// Receipts, payment and subscription notices, and the license emails.
    Billing,
    /// Trial reminders and plan-limit nudges about the cloud app.
    TrialAndUsage,
    /// The daemon install command a user asked to be sent.
    DaemonSetup,
    /// An email when an Issue needs attention.
    IssueAlerts,
    /// The weekly summary of open Issues.
    IssueDigest,
    /// An invitation to join an organization.
    Invitation,
    /// First-run walkthrough nudges.
    ProductOnboarding,
    /// Per-discovery-session digests.
    DiscoveryDigest,
    /// What changed in a new Scanopy release.
    ProductUpdates,
    /// Notice of a change to Scanopy's terms, privacy policy or other legal
    /// documents.
    Legal,
}

impl EmailCategory {
    /// Whether the recipient can switch this category off in Settings →
    /// Email. Required categories carry security, billing, and
    /// account-lifecycle messages and ignore preferences; Settings shows
    /// them as one disabled "Required emails" row.
    pub fn pausable(self) -> bool {
        match self {
            Self::Auth
            | Self::Account
            | Self::Billing
            | Self::DaemonSetup
            | Self::Invitation
            | Self::Legal => false,
            Self::TrialAndUsage
            | Self::IssueAlerts
            | Self::IssueDigest
            | Self::ProductOnboarding
            | Self::DiscoveryDigest
            | Self::ProductUpdates => true,
        }
    }

    /// Whether the cloud app sends this category to an org locked out of it
    /// by a self-hosted license plan (`EmailService::self_hosted_plan_locked`).
    /// `EmailService::dispatch` enforces it, and Settings → Email hides a
    /// toggle that has nothing to act on.
    pub fn sent_while_self_hosted_plan_locked(self) -> bool {
        match self {
            Self::Auth
            | Self::Account
            | Self::Billing
            | Self::DaemonSetup
            | Self::Invitation
            | Self::Legal => true,
            // The cloud trial and plan-limit emails are about the cloud app.
            // A licensed trial gets SelfHostedWelcome and SelfHostedTrialEnding
            // instead, and both are Billing.
            Self::TrialAndUsage => false,
            // Cloud lists a license-plan org's billing Issues and its server limit, which the
            // Issues tab, open to it on Cloud, also shows. The server limit alerts; the digest
            // lists both.
            Self::IssueAlerts | Self::IssueDigest => true,
            // A guide to discovery and topology in an app it can't open.
            Self::ProductOnboarding => false,
            // Every link leads into the locked app, and the org's scans run
            // on its own server.
            Self::DiscoveryDigest => false,
            // Its owners get LicensedServerUpgrade. Its other members get no
            // release email: `ReleaseNotesService` leaves them out, and their
            // own server announces each release to them.
            Self::ProductUpdates => true,
        }
    }

    /// Stable lowercase tag, used as the default `utm_medium`. Coarser than the category, and unchanged since before
    /// categories split by pausability, so analytics keeps its history.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Auth => "auth",
            Self::Account => "account",
            Self::Billing | Self::TrialAndUsage => "billing",
            Self::DaemonSetup => "daemon",
            Self::IssueAlerts | Self::IssueDigest => "issues",
            Self::Invitation | Self::ProductOnboarding => "onboarding",
            Self::DiscoveryDigest => "digest",
            Self::ProductUpdates => "product",
            Self::Legal => "legal",
        }
    }

    /// The pausable category a one-click unsubscribe URL names: by its current id, or by the id
    /// it had when an email already sent was rendered.
    pub fn from_unsubscribe_id(id: &str) -> Option<Self> {
        let id = match id {
            // IssueAlerts was DaemonAlerts until the Issue email replaced the daemon emails.
            "daemon_alerts" => Self::IssueAlerts.id(),
            id => id,
        };
        <Self as strum::IntoEnumIterator>::iter().find(|c| c.pausable() && c.id() == id)
    }
}

/// The id is also the category segment of the one-click unsubscribe URL, so
/// renaming a pausable variant breaks the links in emails already sent. A
/// renamed variant's old id goes in [`EmailCategory::from_unsubscribe_id`].
impl HasId for EmailCategory {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for EmailCategory {
    fn color(&self) -> Color {
        Color::Blue
    }

    fn icon(&self) -> Icon {
        Icon::Mail
    }
}

impl TypeMetadataProvider for EmailCategory {
    fn name(&self) -> &'static str {
        match self {
            Self::Auth => "Sign-in and security",
            Self::Account => "Account",
            Self::Billing => "Billing and license",
            Self::TrialAndUsage => "Trial and usage",
            Self::DaemonSetup => "Daemon setup",
            Self::IssueAlerts => "Issue alerts",
            Self::IssueDigest => "Weekly Issue summary",
            Self::Invitation => "Invitations",
            Self::ProductOnboarding => "Product onboarding",
            Self::DiscoveryDigest => "Discovery digest",
            Self::ProductUpdates => "Product updates",
            Self::Legal => "Legal notices",
        }
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "pausable": self.pausable(),
            "sent_while_self_hosted_plan_locked": self.sent_while_self_hosted_plan_locked()
        })
    }
}

/// The record kept of an email, which names what a customer was told.
#[derive(Debug, Clone, PartialEq, Eq)]
// Built once per email and dropped after its tags are written.
#[allow(clippy::large_enum_variant)]
pub enum EmailRecord {
    /// It says what a customer is charged, when billing starts, changes or stops, or that a
    /// payment failed or is owed. Kept to answer a chargeback.
    Billing(BillingFacts),
    /// Notice of the terms taking effect on `terms_version`.
    Legal { terms_version: NaiveDate },
}

/// What a billing email says about a charge. Each field is set only when the email states it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BillingFacts {
    pub plan: Option<BillingPlan>,
    /// What is or was charged, tax included. For a charge still to come, as of the day the email
    /// was sent. Negative for a credit.
    pub amount_cents: Option<i64>,
    /// The plan's price, when the email names it in place of what is charged.
    pub plan_price_cents: Option<i64>,
    pub currency: Option<String>,
    /// The date the money is or was taken, or a sent invoice is due.
    pub charge_date: Option<DateTime<Utc>>,
    pub invoice_id: Option<String>,
}

impl BillingFacts {
    /// An email that names `plan` and no charge.
    pub fn plan(plan: BillingPlan) -> Self {
        Self {
            plan: Some(plan),
            ..Default::default()
        }
    }

    /// An email naming `plan`'s price and the date it next bills. A plan priced by hand names no
    /// price.
    pub fn plan_charge(plan: &BillingPlan, charge_date: Option<DateTime<Utc>>) -> Self {
        let plan_price_cents = plan.list_price_cents();
        Self {
            plan: Some(*plan),
            plan_price_cents,
            currency: plan_price_cents.map(|_| "usd".to_string()),
            charge_date,
            ..Default::default()
        }
    }
}

/// A binary file delivered alongside an email body (e.g. a Stripe invoice
/// PDF). Carried by value so the bytes are fetched before the email is
/// constructed; the transports base64/MIME-encode them at send time.
pub struct EmailAttachment {
    pub filename: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// An image the HTML shows inline as `cid:<content_id>`, sent as a part of the message rather
/// than fetched, so mail clients show it without loading remote images.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineImage {
    pub content_id: String,
    /// PNG bytes.
    pub bytes: std::borrow::Cow<'static, [u8]>,
}

impl InlineImage {
    /// The row icon tile for `icon` on `color`, as the Setup list and the Issues tab draw it.
    /// `None` for a pair with no rendered tile ([`super::icons::tile_png`]).
    pub fn tile(icon: Icon, color: Color) -> Option<Self> {
        let bytes = super::icons::tile_png(icon, color)?;
        Some(Self {
            content_id: format!("tile-{icon}-{}", color.to_string().to_lowercase()),
            bytes,
        })
    }

    /// A plain icon, as the Inline* callouts draw their title icon ([`super::icons::glyph_png`]).
    pub fn glyph(icon: &'static str) -> Option<Self> {
        let bytes = super::icons::glyph_png(icon)?;
        Some(Self {
            content_id: format!("glyph-{icon}"),
            bytes,
        })
    }

    /// The logo for `logo` at `size`, rendered at build time ([`super::logos::logo_png`]). `None`
    /// when no PNG was rendered for it, and the email shows its line without the logo.
    pub fn logo(logo: Logo, size: LogoSize) -> Option<Self> {
        let bytes = super::logos::logo_png(logo, size)?;
        let id: &'static str = logo.into();
        Some(Self {
            content_id: format!("logo-{}-{}", id.to_lowercase(), size.png_height()),
            bytes,
        })
    }

    /// The `<img>` that shows a logo at `size`: square, or at its own width for a footer link.
    pub fn logo_html(&self, size: LogoSize, alt: &str, style: &str) -> String {
        let height = size.display_height();
        let width = if size.is_square() {
            format!("{height}px")
        } else {
            "auto".to_string()
        };
        let width_attr = if size.is_square() {
            format!(r#" width="{height}""#)
        } else {
            String::new()
        };
        format!(
            r#"<img src="cid:{}"{width_attr} height="{height}" alt="{alt}" style="width: {width}; height: {height}px; border: 0; {style}">"#,
            self.content_id
        )
    }

    /// The `<img>` that shows the tile at 40px, ahead of a card's title.
    pub fn tile_html(&self) -> String {
        format!(
            r#"<img src="cid:{}" width="40" height="40" alt="" style="display: block; width: 40px; height: 40px; border: 0;">"#,
            self.content_id
        )
    }

    /// Each image in `images` once, in first-seen order.
    pub fn distinct<'a>(images: impl IntoIterator<Item = &'a InlineImage>) -> Vec<InlineImage> {
        let mut distinct: Vec<InlineImage> = Vec::new();
        for image in images {
            if !distinct.iter().any(|i| i.content_id == image.content_id) {
                distinct.push(image.clone());
            }
        }
        distinct
    }
}

/// A card header with the row's icon tile on the left of `title_html`, or `title_html` alone with
/// no tile.
pub(super) fn tiled_header(tile: Option<&InlineImage>, title_html: &str) -> String {
    match tile {
        Some(tile) => format!(
            r#"<table role="presentation" cellpadding="0" cellspacing="0" border="0"><tr><td style="padding: 0 12px 0 0; vertical-align: middle;">{}</td><td style="vertical-align: middle;">{title_html}</td></tr></table>"#,
            tile.tile_html()
        ),
        None => title_html.to_string(),
    }
}

/// A single transactional email.
///
/// Implementors are plain data structs carrying the template variables for one
/// message. The contract is compile-enforced: [`subject`](Email::subject) and
/// [`body_html`](Email::body_html) return owned `String` (never `Option`), so
/// it is impossible to construct an email missing its subject or body, and
/// there is no string-keyed lookup that could silently miss — each email is a
/// distinct type selected at the call site.
///
/// [`render_html`](Email::render_html) / [`render_text`](Email::render_text)
/// wrap the body in the shared chrome and expand the three layout tokens
/// (`{current_year}`, `{base_url}`, `{utm}`); individual emails never override
/// them.
pub trait Email: Send + Sync {
    /// Whether the email goes out when its trigger happens, or through the dispatcher at a
    /// [`ScheduledEmail`] priority. No default, so a new email states one or the other, and a
    /// scheduled one gets its place in the dispatcher's order.
    fn delivery(&self) -> Delivery;

    /// The fully-rendered subject line. Implementors substitute any
    /// subject-level variables themselves.
    fn subject(&self) -> String;

    /// The line inbox clients show after the subject: what the email is for, with its specific
    /// fact where it has one, and never the subject again. Plain text; [`render_html`] escapes
    /// it into the hidden preheader, and [`render_text`] puts it on the first line. No default,
    /// so a new email writes its own instead of the clients picking text from its body.
    ///
    /// [`render_html`]: Email::render_html
    /// [`render_text`]: Email::render_text
    fn preview(&self) -> String;

    /// The inner content HTML — the message's `<tr>` rows. The shared header,
    /// logo, and footer are added by [`render_html`](Email::render_html); do
    /// not include them here. May contain the `{base_url}` and `{utm}` tokens.
    fn body_html(&self) -> String;

    /// What this email is about. Required of every email, so a new message
    /// cannot be added without deciding whether it can be paused and whether
    /// a locked org gets it.
    fn category(&self) -> EmailCategory;

    /// The lasting record Scanopy Cloud keeps of this email, or `None` for an email whose
    /// delivery events are discarded after a day. No default, so a new email decides whether
    /// it is evidence of what a customer was told.
    fn record(&self) -> Option<EmailRecord>;

    /// The `utm_campaign` slug for this email's CTAs.
    fn campaign(&self) -> &'static str;

    /// The `utm_medium` value for this email's CTAs. Defaults to the
    /// category's tag (`auth`, `billing`, `onboarding`, `daemon`, `account`,
    /// `digest`) so analytics gets a useful split out of the box. Override
    /// only when a particular email warrants a different bucket.
    fn utm_medium(&self) -> &'static str {
        self.category().tag()
    }

    /// Bare UTM query-string fragment — no leading `?` or `&`. Single
    /// source of truth for the UTM format; consumed by [`with_utm`] for
    /// dynamic URL construction and by the `{utm}` token substitution in
    /// [`render_html`].
    fn utm_qs(&self) -> String {
        format!(
            "utm_source=email&utm_campaign={}&utm_medium={}",
            self.campaign(),
            self.utm_medium(),
        )
    }

    /// Append the standard UTM tracking query to a URL. Picks `?` vs `&`
    /// based on whether the URL already has a query string.
    fn with_utm(&self, url: &str) -> String {
        let sep = if url.contains('?') { '&' } else { '?' };
        format!("{url}{sep}{}", self.utm_qs())
    }

    /// Wrap the body in the shared chrome and substitute the layout tokens.
    ///
    /// `self_hosted` gates the footer's sender-identification block: cloud
    /// sends originate from Scanopy LLC and disclose the LLC + postal address,
    /// while self-hosted sends are relayed by the operator's own mail server,
    /// so that disclosure is replaced by a plain copyright line.
    fn render_html(&self, base_url: &str, self_hosted: bool) -> String {
        render_layout(
            self,
            base_url,
            self_hosted,
            &preheader_html(&self.preview()),
        )
    }

    /// Plaintext alternative: the preview line, then the wrapped HTML converted. The conversion
    /// runs without the preheader, which html2text would print again with its filler.
    fn render_text(&self, base_url: &str, self_hosted: bool) -> String {
        format!(
            "{}\n\n{}",
            self.preview(),
            strip_html_tags(render_layout(self, base_url, self_hosted, ""))
        )
    }

    /// Binary files to deliver with the message. Default-empty so the vast
    /// majority of emails opt out by doing nothing; transports MIME/base64
    /// encode whatever is returned. Bytes must be fetched before the email is
    /// constructed (this is sync), so an attaching email holds them by value.
    fn attachments(&self) -> Vec<EmailAttachment> {
        Vec::new()
    }

    /// Images the body shows as `cid:` references, one per distinct image. Default-empty.
    fn body_inline_images(&self) -> Vec<InlineImage> {
        Vec::new()
    }

    /// Every image the HTML shows as a `cid:` reference, once each: the header and footer logos
    /// and the body's images. The transports send them in a `multipart/related` part with the
    /// HTML.
    fn inline_images(&self) -> Vec<InlineImage> {
        let chrome = chrome_images();
        InlineImage::distinct(chrome.iter().chain(self.body_inline_images().iter()))
    }
}

/// `email`'s body in the shared chrome, with the layout tokens substituted and `preheader_html`
/// as the first element of `<body>`. The preheader goes in last, so text in it (a site or
/// organization name) never expands as a token, and only into the header's slot.
fn render_layout<E: Email + ?Sized>(
    email: &E,
    base_url: &str,
    self_hosted: bool,
    preheader_html: &str,
) -> String {
    let year = crate::server::shared::clock::now().format("%Y").to_string();
    let footer_legal = if self_hosted {
        FOOTER_LEGAL_SELF_HOSTED
    } else {
        FOOTER_LEGAL_CLOUD
    };
    format!("{}{}{}", EMAIL_HEADER, email.body_html(), EMAIL_FOOTER)
        .replace("{scanopy_logo}", &chrome_logo_html(Logo::Scanopy))
        .replace("{discord_logo}", &chrome_logo_html(Logo::Discord))
        .replace("{github_logo}", &chrome_logo_html(Logo::GitHub))
        .replace("{footer_legal}", footer_legal)
        // Before the two tokens below, which the link itself contains.
        .replace("{preferences_url}", links::SETTINGS_EMAIL)
        .replace("{current_year}", &year)
        .replace("{base_url}", base_url)
        .replace("{utm}", &email.utm_qs())
        .replacen("{preheader}", preheader_html, 1)
}

/// How many times [`PREHEADER_FILLER`] repeats after the preview: enough to fill the widest
/// desktop preview, so no client pulls body text in after a short line.
const PREHEADER_FILLER_REPEAT: usize = 150;

/// Invisible characters that fill the preview after its text. `&#847;` (combining grapheme
/// joiner) joins the usual `&zwnj;&nbsp;` pair because some clients collapse a run of the pair
/// alone and then show body text.
const PREHEADER_FILLER: &str = "&#847;&zwnj;&nbsp;";

/// The hidden preheader: `preview`, escaped, and the filler, in a `div` no client displays.
fn preheader_html(preview: &str) -> String {
    format!(
        r#"<div style="display: none; max-height: 0; max-width: 0; overflow: hidden; mso-hide: all; opacity: 0; font-size: 1px; line-height: 1px; color: #f5f5f5;">{}{}</div>"#,
        compose::html_escape(preview),
        PREHEADER_FILLER.repeat(PREHEADER_FILLER_REPEAT)
    )
}

/// The rendered images of the header and footer logos every email shows. A logo with no
/// rendered PNG is left out, and the layout draws nothing in its place.
fn chrome_images() -> Vec<InlineImage> {
    CHROME_LOGOS
        .into_iter()
        .filter_map(|(logo, size)| InlineImage::logo(logo, size))
        .collect()
}

/// The `<img>` the layout draws for a header or footer logo, or nothing when it has no PNG.
fn chrome_logo_html(logo: Logo) -> String {
    let Some((_, size)) = CHROME_LOGOS.into_iter().find(|(l, _)| *l == logo) else {
        return String::new();
    };
    let id: &'static str = logo.into();
    InlineImage::logo(logo, size)
        .map(|image| image.logo_html(size, id, "display: block;"))
        .unwrap_or_default()
}

/// Strip HTML tags for the plain-text multipart alternative.
pub fn strip_html_tags(html: String) -> String {
    // The layout tables are presentational. Their borders would print as rows of `─`, and
    // Gmail shows the plain text after the preview line in the inbox.
    html2text::config::plain()
        .no_table_borders()
        .string_from_read(html.as_bytes(), 80)
        .unwrap_or_else(|_| html.to_string())
}

pub const EMAIL_HEADER: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Scanopy</title>
</head>
<body style="margin: 0; padding: 0; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, 'Helvetica Neue', Arial, sans-serif; background-color: #f5f5f5;">{preheader}
    <table role="presentation" style="width: 100%; border-collapse: collapse; background-color: #f5f5f5;">
        <tr>
            <td align="center" style="padding: 40px 20px;">
                <table role="presentation" style="max-width: 600px; width: 100%; border-collapse: collapse; background-color: #ffffff; border-radius: 8px; box-shadow: 0 2px 4px rgba(0, 0, 0, 0.1);">
                    <!-- Header with Logo -->
                    <tr>
                        <td align="center" style="padding: 40px 40px 30px 40px;">
                            {scanopy_logo}
                        </td>
                    </tr>
"#;

pub const EMAIL_FOOTER: &str = r#"                    <!-- Footer -->
                    <tr>
                        <td align="center" style="padding: 30px 40px 20px 40px; background-color: #f9fafb; border-radius: 0 0 8px 8px;">
                            <!-- Social Links -->
                            <table role="presentation" style="margin: 0 auto 20px auto; border-collapse: collapse;">
                                <tr>
                                    <td style="padding: 0 10px;">
                                        <a href="https://discord.com/invite/b7ffQr8AcZ" style="display: inline-block;">
                                            {discord_logo}
                                        </a>
                                    </td>
                                    <td style="padding: 0 10px;">
                                        <a href="https://github.com/scanopy/scanopy" style="display: inline-block;">
                                            {github_logo}
                                        </a>
                                    </td>
                                </tr>
                            </table>

                            <p style="margin: 0 0 12px 0; font-size: 12px; line-height: 18px; color: #9ca3af;"><a href="{preferences_url}" style="color: #6b7280; text-decoration: underline;">Manage email preferences</a></p>
{footer_legal}
                        </td>
                    </tr>
                </table>
            </td>
        </tr>
    </table>
</body>
</html>
"#;

/// Footer sender-identification block for cloud sends: Scanopy LLC is the
/// commercial sender, so it discloses the entity and its postal address
/// (standard commercial-email sender identification).
pub const FOOTER_LEGAL_CLOUD: &str = r#"                            <p style="margin: 0; font-size: 12px; line-height: 18px; color: #9ca3af;">© {current_year} Scanopy LLC. All rights reserved.</p>
                            <p style="margin: 8px 0 0 0; font-size: 12px; line-height: 18px; color: #9ca3af;">Scanopy LLC &middot; 418 Broadway Ste N, Albany, NY 12207</p>"#;

/// Footer block for self-hosted sends: the operator's own mail server relays
/// these and there is no commercial relationship with Scanopy LLC to disclose,
/// so the LLC + address line is dropped for a plain branding line.
pub const FOOTER_LEGAL_SELF_HOSTED: &str = r#"                            <p style="margin: 0; font-size: 12px; line-height: 18px; color: #9ca3af;">© {current_year} Scanopy</p>"#;

#[cfg(test)]
mod tests;
