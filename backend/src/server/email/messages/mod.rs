//! Transactional email messages.
//!
//! Each email lives in its own file as a plain data struct holding that
//! message's template variables, plus an `impl Email`. Adding a new email is:
//! create a file here, define the struct, `impl Email` — no central registry
//! to edit. The transports ([`super::smtp`] / [`super::logging`]) dispatch on
//! `&dyn Email` and never need to know which concrete email they're sending.

mod airgap_expiring;
mod airgap_renewal;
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
mod trial_ending;
mod trial_expired;
mod trial_extended;
mod trial_started;
mod usage_summary;
mod verification;

use super::logos::{CHROME_LOGOS, LogoSize};
use crate::server::shared::logos::Logo;
use strum::{EnumIter, IntoStaticStr};

pub use super::dispatch::{Delivery, ScheduledEmail};

use crate::server::shared::types::{
    Color,
    icon::Icon,
    metadata::{EntityMetadataProvider, HasId, TypeMetadataProvider},
};

pub use airgap_expiring::AirgapExpiring;
pub use airgap_renewal::AirgapRenewal;
pub use cancellation_initiated::CancellationInitiated;
pub use checkout_completed::CheckoutCompleted;
pub use compose::{BILLING_DETAILS_TAGLINE, Body, Content, trial_extension_offer};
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
pub use self_hosted_welcome::SelfHostedWelcome;
pub use setup_digest::{SetupDigest, SetupLine};
pub use subscription_cancelled::SubscriptionCancelled;
pub use subscription_paused::SubscriptionPaused;
pub use subscription_reactivated::SubscriptionReactivated;
pub use subscription_resumed::SubscriptionResumed;
pub use terms_update::TermsUpdate;
pub use trial_converted::TrialConverted;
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

    /// The inner content HTML — the message's `<tr>` rows. The shared header,
    /// logo, and footer are added by [`render_html`](Email::render_html); do
    /// not include them here. May contain the `{base_url}` and `{utm}` tokens.
    fn body_html(&self) -> String;

    /// What this email is about. Required of every email, so a new message
    /// cannot be added without deciding whether it can be paused and whether
    /// a locked org gets it.
    fn category(&self) -> EmailCategory;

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
        let year = crate::server::shared::clock::now().format("%Y").to_string();
        let footer_legal = if self_hosted {
            FOOTER_LEGAL_SELF_HOSTED
        } else {
            FOOTER_LEGAL_CLOUD
        };
        format!("{}{}{}", EMAIL_HEADER, self.body_html(), EMAIL_FOOTER)
            .replace("{scanopy_logo}", &chrome_logo_html(Logo::Scanopy))
            .replace("{discord_logo}", &chrome_logo_html(Logo::Discord))
            .replace("{github_logo}", &chrome_logo_html(Logo::GitHub))
            .replace("{footer_legal}", footer_legal)
            // Before the two tokens below, which the link itself contains.
            .replace("{preferences_url}", links::SETTINGS_EMAIL)
            .replace("{current_year}", &year)
            .replace("{base_url}", base_url)
            .replace("{utm}", &self.utm_qs())
    }

    /// Plaintext alternative, derived from the wrapped HTML.
    fn render_text(&self, base_url: &str, self_hosted: bool) -> String {
        strip_html_tags(self.render_html(base_url, self_hosted))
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

    /// Tags this email adds to the SES message tags every cloud send carries
    /// (`category`, `campaign`, `user_id`), as `(name, value)`. Values hold
    /// only ASCII letters, digits, `_` and `-`. Default-empty.
    fn ses_message_tags(&self) -> Vec<(&'static str, String)> {
        Vec::new()
    }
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
    html2text::from_read(html.as_bytes(), 80).unwrap_or_else(|_| html.to_string())
}

pub const EMAIL_HEADER: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Scanopy</title>
</head>
<body style="margin: 0; padding: 0; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, 'Helvetica Neue', Arial, sans-serif; background-color: #f5f5f5;">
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
mod tests {
    use super::*;
    use crate::server::digest::payload::DiscoveryDigestPayload;
    use crate::server::license::types::LicenseKeyType;
    use crate::server::shared::entities::EntityDiscriminants;
    use crate::server::shared::events::types::TrialExtensionSource;
    use crate::server::sites::r#impl::DEFAULT_STALE_AFTER_HOURS;
    use uuid::Uuid;

    /// Every setup item and Issue type has a rendered tile for its icon on its color, so no row
    /// in a digest goes without one. Run `make generate-fixtures` when this fails.
    #[test]
    fn every_setup_item_and_issue_type_has_a_tile() {
        use crate::server::{
            issues::types::IssueDiscriminants, setup::types::SetupItemDiscriminants,
        };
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
                provider_name: "Google",
            },
        );
        f(
            "oidc_unlinked",
            &OidcUnlinked {
                provider_name: "Google",
            },
        );
        f(
            "email_changed_old",
            &EmailChangedOld {
                new_email: "new@example.test",
            },
        );
        f(
            "invite",
            &Invite {
                url: "https://app.example.test/invite/abc",
                inviter: "owner@example.test",
            },
        );
        f(
            "install_command",
            &InstallCommand {
                install_command: "curl … | sh",
                target: install_command::InstallTarget::Daemon { os: "linux" },
            },
        );
        f(
            "server_install_command",
            &InstallCommand {
                install_command: "mkdir -p scanopy && cd scanopy\nSCANOPY_SMTP_PASSWORD=<SMTP_PASSWORD>",
                target: install_command::InstallTarget::Server {
                    method: crate::server::license::install_artifacts::ServerInstallMethod::Compose,
                    prepare: None,
                },
            },
        );
        f(
            "server_install_command_air_gapped",
            &InstallCommand {
                install_command: "docker load -i scanopy-images.tar",
                target: install_command::InstallTarget::Server {
                    method: crate::server::license::install_artifacts::ServerInstallMethod::Compose,
                    prepare: Some("mkdir -p scanopy && cd scanopy"),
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
                    chip("Office LAN", EntityDiscriminants::Discovery),
                    chip("daemon-1", EntityDiscriminants::Daemon),
                ],
                action: "Run scan again".to_string(),
                link: links::APP_ISSUES.to_string(),
                tile: InlineImage::tile(Icon::Radar, Color::Green),
            },
            IssueLine {
                name: "Daemon needs attention".to_string(),
                about: Some("daemon-2 on Home (Deprecated)".to_string()),
                sentence: "The daemon's release is deprecated and stops being supported on its sunset date.".to_string(),
                deadline: Some(crate::server::shared::clock::now() + chrono::Duration::days(30)),
                priority: crate::server::issues::types::IssuePriority::Deadline,
                category: crate::server::issues::types::IssueCategory::Daemons,
                chips: vec![
                    chip("daemon-2", EntityDiscriminants::Daemon),
                    chip("Home", EntityDiscriminants::Site),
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
                    organization_name: "Acme <Labs>",
                    deletion_date: "March 1, 2029",
                    final_notice,
                },
            );
        }
        f(
            "inactive_organization_deleted",
            &InactiveOrganizationDeleted {
                organization_name: "Acme",
            },
        );
        f(
            "trial_started",
            &TrialStarted {
                plan_name: "Pro",
                trial_days: 14,
                billing_period: "Monthly",
            },
        );
        f(
            "trial_ending_has_payment",
            &TrialEnding {
                has_payment: true,
                plan_name: "Pro",
                billing_period: "Monthly",
                hosts_count: 12,
                sites_count: 3,
                daemons_count: 2,
                services_count: 20,
                days_into_trial: 11,
                can_extend: true,
            },
        );
        f(
            "trial_ending_no_payment",
            &TrialEnding {
                has_payment: false,
                plan_name: "Pro",
                billing_period: "Monthly",
                hosts_count: 12,
                sites_count: 3,
                daemons_count: 2,
                services_count: 20,
                days_into_trial: 11,
                can_extend: true,
            },
        );
        f(
            "trial_expired",
            &TrialExpired {
                plan_name: "Pro",
                billing_period: "Monthly",
            },
        );
        for source in [TrialExtensionSource::User, TrialExtensionSource::Staff] {
            for end in [
                ExtendedTrialEnd::Converts,
                ExtendedTrialEnd::NoPaymentMethod,
                ExtendedTrialEnd::CancellationScheduled,
            ] {
                for key_expires in [None, Some("March 3, 2027")] {
                    f(
                        &format!("trial_extended_{source}_{end:?}_{key_expires:?}"),
                        &TrialExtended {
                            source,
                            plan_name: "Pro",
                            billing_period: "Monthly",
                            days_added: 7,
                            new_trial_end: "March 1, 2027",
                            end,
                            key_expires,
                        },
                    );
                }
            }
        }
        f(
            "trial_converted",
            &TrialConverted {
                plan_name: "Pro",
                billing_period: "Monthly",
            },
        );
        f(
            "plan_changed",
            &PlanChanged {
                plan_name: "Pro",
                ended_license: None,
            },
        );
        f(
            "plan_changed_from_self_hosted",
            &PlanChanged {
                plan_name: "Pro",
                ended_license: Some(LicenseKeyType::Online),
            },
        );
        f(
            "plan_changed_from_self_hosted_airgapped",
            &PlanChanged {
                plan_name: "Pro",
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
        f("payment_recovered", &PaymentRecovered { amount: "$14.99" });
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
                plan_name: "Self-Hosted Standard",
                amount: "$4,000.00",
                due_date: "October 18, 2026",
                po_number: Some("PO-4471"),
                cta_href: "https://billing.example.test/invoice/abc",
            },
        );
        f(
            "invoice_issued",
            &InvoiceIssued {
                plan_name: "Self-Hosted Standard",
                amount: "$4,000.00",
                due_date: "October 18, 2026",
                po_number: None,
                cta_href: "https://billing.example.test/invoice/abc",
            },
        );
        f(
            "invoice_finalization_failed",
            &InvoiceFinalizationFailed {
                plan_name: "Self-Hosted Standard",
                reason: "We could not determine the customer's tax location.",
            },
        );
        f(
            "invoice_credited",
            &InvoiceCredited {
                plan_name: "Self-Hosted Standard",
                credit: "$1,999.98",
            },
        );
        f(
            "invoice_overdue_with_po",
            &InvoiceOverdue {
                plan_name: "Self-Hosted Standard",
                amount: "$4,000.00",
                due_date: "October 18, 2026",
                key_expires: "November 17, 2026",
                po_number: Some("PO-4471"),
                cta_href: "https://billing.example.test/invoice/abc",
            },
        );
        f(
            "invoice_overdue",
            &InvoiceOverdue {
                plan_name: "Self-Hosted Standard",
                amount: "$4,000.00",
                due_date: "October 18, 2026",
                key_expires: "November 17, 2026",
                po_number: None,
                cta_href: "https://billing.example.test/invoice/abc",
            },
        );
        f(
            "cancellation_initiated",
            &CancellationInitiated {
                period_end: "January 1, 2026",
                licensed: false,
            },
        );
        f(
            "cancellation_initiated_self_hosted",
            &CancellationInitiated {
                period_end: "January 1, 2026",
                licensed: true,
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
            &CheckoutCompleted { plan_name: "Pro" },
        );
        f(
            "self_hosted_welcome_trial",
            &SelfHostedWelcome {
                plan_name: "Self-Hosted Standard",
                trial_days: Some(14),
                onboarding_call: false,
            },
        );
        f(
            "self_hosted_welcome_onboarding_call",
            &SelfHostedWelcome {
                plan_name: "Self-Hosted Plus",
                trial_days: None,
                onboarding_call: true,
            },
        );
        f(
            "airgap_renewal",
            &AirgapRenewal {
                plan_name: "Self-Hosted Plus",
                current_key_expires: "October 15, 2026",
                renewed_through: "October 1, 2027",
            },
        );
        f(
            "airgap_expiring",
            &AirgapExpiring {
                plan_name: "Self-Hosted Plus",
                key_expires: "October 15, 2026",
                renews_at: "October 1, 2026",
                amount: "$6,000.00",
            },
        );
        f(
            "self_hosted_payment_failed_airgapped",
            &SelfHostedPaymentFailed {
                key_expires: "October 1, 2026",
                air_gapped: true,
            },
        );
        f(
            "self_hosted_payment_failed_online",
            &SelfHostedPaymentFailed {
                key_expires: "October 1, 2026",
                air_gapped: false,
            },
        );
        f(
            "self_hosted_trial_ending_has_payment",
            &SelfHostedTrialEnding {
                plan_name: "Self-Hosted Standard",
                billing_period: "Yearly",
                has_payment: true,
                key_expires: "October 8, 2026",
                can_extend: true,
                server_connected: true,
                air_gapped: false,
            },
        );
        f(
            "self_hosted_trial_ending_no_payment",
            &SelfHostedTrialEnding {
                plan_name: "Self-Hosted Standard",
                billing_period: "Yearly",
                has_payment: false,
                key_expires: "October 8, 2026",
                can_extend: true,
                server_connected: true,
                air_gapped: false,
            },
        );
        f(
            "self_hosted_trial_ending_no_server",
            &SelfHostedTrialEnding {
                plan_name: "Self-Hosted Standard",
                billing_period: "Yearly",
                has_payment: false,
                key_expires: "October 8, 2026",
                can_extend: true,
                server_connected: false,
                air_gapped: false,
            },
        );
        f(
            "self_hosted_license_ended_trial",
            &SelfHostedLicenseEnded {
                plan_name: "Self-Hosted Standard",
                was_trial: true,
                air_gapped: false,
                key_expires: "March 22, 2026",
                defaulted: false,
                server_connected: true,
            },
        );
        f(
            "self_hosted_license_ended_trial_no_server",
            &SelfHostedLicenseEnded {
                plan_name: "Self-Hosted Standard",
                was_trial: true,
                air_gapped: false,
                key_expires: "March 22, 2026",
                defaulted: false,
                server_connected: false,
            },
        );
        f(
            "self_hosted_license_ended_cancelled_online",
            &SelfHostedLicenseEnded {
                plan_name: "Self-Hosted Plus",
                was_trial: false,
                air_gapped: false,
                key_expires: "March 22, 2026",
                defaulted: false,
                server_connected: true,
            },
        );
        f(
            "self_hosted_license_ended_cancelled_airgapped",
            &SelfHostedLicenseEnded {
                plan_name: "Self-Hosted Plus",
                was_trial: false,
                air_gapped: true,
                key_expires: "March 22, 2026",
                defaulted: false,
                server_connected: true,
            },
        );
        f(
            "self_hosted_license_ended_defaulted",
            &SelfHostedLicenseEnded {
                plan_name: "Self-Hosted Standard",
                was_trial: false,
                air_gapped: false,
                key_expires: "March 22, 2026",
                defaulted: true,
                server_connected: true,
            },
        );
        f(
            "self_hosted_license_resumed_online",
            &SelfHostedLicenseResumed {
                plan_name: "Self-Hosted Standard",
                resumes_through: "March 22, 2027",
                air_gapped: false,
            },
        );
        f(
            "self_hosted_license_resumed_airgapped",
            &SelfHostedLicenseResumed {
                plan_name: "Self-Hosted Plus",
                resumes_through: "March 22, 2027",
                air_gapped: true,
            },
        );
        f(
            "self_hosted_plan_changed_online",
            &SelfHostedPlanChanged {
                plan_name: "Self-Hosted Plus",
                air_gapped: false,
            },
        );
        f(
            "self_hosted_plan_changed_airgapped",
            &SelfHostedPlanChanged {
                plan_name: "Self-Hosted Plus",
                air_gapped: true,
            },
        );
        f(
            "usage_summary_attached",
            &UsageSummary {
                period: "Dec 1, 2025 – Jan 1, 2026",
                invoice_date: "January 1, 2026",
                total: "$14.99",
                attachment: Some(EmailAttachment {
                    filename: "scanopy-invoice-in_123.pdf".to_string(),
                    content_type: "application/pdf".to_string(),
                    bytes: vec![0x25, 0x50, 0x44, 0x46],
                }),
                hosted_invoice_url: None,
            },
        );
        f(
            "usage_summary_hosted_link",
            &UsageSummary {
                period: "Dec 1, 2025 – Jan 1, 2026",
                invoice_date: "January 1, 2026",
                total: "$14.99",
                attachment: None,
                hosted_invoice_url: Some("https://billing.example.test/invoice/abc"),
            },
        );
        f(
            "plan_limit_approaching_overage",
            &PlanLimitApproaching {
                first_name: None,
                limit_type: "hosts",
                current_count: 8,
                limit: 10,
                plan_name: "Pro",
                has_overage: true,
            },
        );
        f(
            "plan_limit_approaching_no_overage",
            &PlanLimitApproaching {
                first_name: None,
                limit_type: "hosts",
                current_count: 8,
                limit: 10,
                plan_name: "Pro",
                has_overage: false,
            },
        );
        f(
            "plan_limit_reached_overage",
            &PlanLimitReached {
                first_name: Some("Ada"),
                limit_type: "hosts",
                current_count: 10,
                limit: 10,
                plan_name: "Pro",
                has_overage: true,
            },
        );
        f(
            "plan_limit_reached_no_overage",
            &PlanLimitReached {
                first_name: Some("Ada"),
                limit_type: "hosts",
                current_count: 10,
                limit: 10,
                plan_name: "Pro",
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
            site_name: "Home".to_string(),
            started_at: crate::server::shared::clock::now(),
            finished_at: crate::server::shared::clock::now(),
            stale_after_hours: DEFAULT_STALE_AFTER_HOURS,
            subnets_scanned: vec![],
            hosts_added: vec![],
            hosts_stale: vec![],
            hosts_changed: vec![],
            vlans_added: vec![],
            vlans_stale: vec![],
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
                has_payment: false,
                plan_name: "Pro",
                billing_period: "Monthly",
                hosts_count: 0,
                sites_count: 0,
                daemons_count: 0,
                services_count: 0,
                days_into_trial: 11,
                can_extend,
            };
            let self_hosted = SelfHostedTrialEnding {
                plan_name: "Self-Hosted Standard",
                billing_period: "Yearly",
                has_payment: true,
                key_expires: "October 8, 2026",
                can_extend,
                server_connected: true,
                air_gapped: false,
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
                plan_name: "Self-Hosted Standard",
                billing_period: "Yearly",
                has_payment: false,
                key_expires: "October 8, 2026",
                can_extend: false,
                server_connected,
                air_gapped: false,
            }
            .body_html();
            assert_eq!(ending.contains(links::SERVER_SETUP), !server_connected);
            assert_eq!(ending.contains("October 8, 2026"), server_connected);

            let ended = SelfHostedLicenseEnded {
                plan_name: "Self-Hosted Standard",
                was_trial: true,
                air_gapped: false,
                key_expires: "March 22, 2026",
                defaulted: false,
                server_connected,
            }
            .body_html();
            assert_eq!(ended.contains("March 22, 2026"), server_connected);
        }
    }
}
