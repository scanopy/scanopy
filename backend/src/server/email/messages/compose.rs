//! Reusable HTML chrome for transactional emails.
//!
//! [`Body`] composes an email's inner `<tr>` rows from declarative content, so
//! individual messages declare *what* they say rather than re-implementing the
//! repeated table layout and inline styling. Output is byte-for-byte identical
//! to the hand-written blocks these helpers replace — the `email_body_snapshots`
//! test locks that contract.
//!
//! A typical message:
//!
//! ```ignore
//! Body::new()
//!     .content(
//!         Content::new()
//!             .heading("Reset Your Password")
//!             .paragraph("Hi there,")
//!             .paragraph("We received a request to reset your password."),
//!     )
//!     .cta(&reset_url, "Reset Password")
//!     .alt_link(&reset_url)
//!     .notice("Security Notice", "This link expires in 24 hours.")
//!     .render()
//! ```

use chrono::{DateTime, Utc};

use super::BillingFacts;
use crate::server::{
    billing::types::base::{BillingPlan, UpcomingInvoice},
    email::service::{format_cents, format_plan_price, format_timestamp},
};

/// Closing line of the billing emails that name no amount, or only a list price, which leaves out
/// any active discount.
pub const BILLING_DETAILS_TAGLINE: &str = "Visit your Billing page for full details.";

/// The trial-ending emails' offer of the org's one self-serve extension,
/// linking to the Billing tab that holds the extend action.
pub fn trial_extension_offer() -> String {
    format!(
        r#"Need more time? <a href="{}" style="color: #2563eb; text-decoration: none;">Extend your trial by {} days</a>, once."#,
        super::links::SETTINGS_BILLING,
        crate::server::billing::plans::TRIAL_EXTENSION_DAYS
    )
}

/// A charge a notice announces before it is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComingCharge {
    pub plan: BillingPlan,
    /// The org pays by sent invoice: nothing is charged that day, an invoice is sent.
    pub bills_by_invoice: bool,
    /// When the org row says the subscription bills, for a charge Stripe wasn't read for.
    pub expected_at: DateTime<Utc>,
    /// What Stripe would bill today. Without it the notice names the plan's price, which is not
    /// what the customer is charged once discounts, credit, extras or tax apply.
    pub upcoming: Option<UpcomingInvoice>,
}

impl ComingCharge {
    pub fn bills_at(&self) -> DateTime<Utc> {
        self.upcoming
            .as_ref()
            .map_or(self.expected_at, |invoice| invoice.bills_at)
    }

    /// The day the charge comes, as the email writes it.
    pub fn date(&self) -> String {
        format_timestamp(self.bills_at())
    }

    /// Discounts or credit cover all of it, as of today.
    pub fn is_free(&self) -> bool {
        self.upcoming
            .as_ref()
            .is_some_and(|invoice| invoice.amount_cents <= 0)
    }

    /// What is billed, when and how.
    pub fn notice(&self) -> String {
        let on = self.date();
        if self.is_free() {
            return format!("You won't be charged on {on}.");
        }
        let amount = self
            .upcoming
            .as_ref()
            .map(|invoice| format_cents(invoice.amount_cents, &invoice.currency));
        match (amount, self.bills_by_invoice) {
            (Some(amount), false) => format!("We'll charge {amount} on {on}."),
            (Some(amount), true) => format!("We'll send an invoice for {amount} on {on}."),
            (None, false) => with_plan_price(
                format!("We'll charge your payment method on {on}."),
                &self.plan,
            ),
            (None, true) => with_plan_price(format!("We'll send an invoice on {on}."), &self.plan),
        }
    }

    /// [`Self::notice`], with what the amount includes and what can still move it, for the body of
    /// the email.
    pub fn explained(&self) -> String {
        let basis = if self.is_free() {
            "Your discounts or credit cover the full amount as of today. That changes if your plan, seats, sites or discounts change before then."
        } else if self.upcoming.is_some() {
            "That is the amount as of today, with any discounts, credit, extras and tax. It changes if your plan, seats, sites or discounts change before then."
        } else {
            "Settings > Billing shows your plan and extras."
        };
        format!("{} {basis}", self.notice())
    }

    pub fn facts(&self) -> BillingFacts {
        match &self.upcoming {
            Some(invoice) => BillingFacts {
                plan: Some(self.plan),
                amount_cents: Some(invoice.amount_cents),
                currency: Some(invoice.currency.clone()),
                charge_date: Some(invoice.bills_at),
                ..Default::default()
            },
            None => BillingFacts::plan_charge(&self.plan, Some(self.expected_at)),
        }
    }
}

/// The plan's price and what it leaves out, or `None` for a plan priced by hand.
fn plan_price_sentence(plan: &BillingPlan) -> Option<String> {
    plan.list_price_cents()?;
    Some(format!(
        "Your plan's price is {}, before discounts, extras and tax.",
        format_plan_price(plan)
    ))
}

fn with_plan_price(sentence: String, plan: &BillingPlan) -> String {
    match plan_price_sentence(plan) {
        Some(price) => format!("{sentence} {price}"),
        None => sentence,
    }
}

/// What a plan just bought costs and when it renews, or `None` for a plan with no list price.
pub fn price_and_renewal(plan: &BillingPlan, renews_at: Option<DateTime<Utc>>) -> Option<String> {
    let price = plan_price_sentence(plan)?;
    let renewal = renews_at.map_or_else(String::new, |at| {
        format!(" It renews on {}.", format_timestamp(at))
    });
    Some(format!(
        "{price}{renewal} Change or cancel it in Settings > Billing."
    ))
}

/// The title icon of [`Content::checklist`], as the app's `InlineCallout` draws it.
pub const CALLOUT_ICON: &str = "clipboard-list";

/// Escape text for an HTML element body or a quoted attribute.
pub(crate) fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// 20-space indent for section-level tags (`<tr>`, `<!-- … -->`).
const SECTION: &str = "                    ";
/// 28-space indent for inline children inside a content `<td>`.
const CHILD: &str = "                            ";

/// Inline content that lives inside a content section's `<td>`: headings,
/// paragraphs, and (via [`raw`](Content::raw)) bespoke blocks like lists or
/// tables.
#[derive(Default)]
pub struct Content {
    inner: String,
}

impl Content {
    pub fn new() -> Self {
        Self::default()
    }

    /// Centered page `<h1>` heading.
    pub fn heading(self, text: &str) -> Self {
        self.child(&format!(
            r#"<h1 style="margin: 0 0 20px 0; font-size: 24px; font-weight: 600; color: #1a1a1a; text-align: center;">{text}</h1>"#
        ))
    }

    /// Left-aligned `<h2>` subheading.
    pub fn subheading(self, text: &str) -> Self {
        self.child(&format!(
            r#"<h2 style="margin: 0 0 12px 0; font-size: 18px; font-weight: 600; color: #1a1a1a;">{text}</h2>"#
        ))
    }

    /// Standard body paragraph. `html` may carry inline markup (`<strong>`,
    /// `<a>`, …).
    pub fn paragraph(self, html: &str) -> Self {
        self.child(&format!(
            r#"<p style="margin: 0 0 20px 0; font-size: 16px; line-height: 24px; color: #4a4a4a;">{html}</p>"#
        ))
    }

    /// Small grey fine print (disclaimers, footnotes).
    pub fn fine_print(self, html: &str) -> Self {
        self.child(&format!(
            r#"<p style="margin: 0 0 20px 0; font-size: 12px; line-height: 18px; color: #9ca3af;">{html}</p>"#
        ))
    }

    /// A text link on its own line, quieter than the section-level
    /// [`Body::cta`] button.
    pub fn link(self, href: &str, label: &str) -> Self {
        self.child(&format!(
            r#"<p style="margin: 0 0 24px 0; font-size: 14px; line-height: 20px;"><a href="{href}" style="color: #2563eb; font-weight: 500;">{label}</a></p>"#
        ))
    }

    /// A blue box with a link, the email form of the app's inline info.
    pub fn info(self, text: &str, href: &str, label: &str) -> Self {
        self.child(&format!(
            r#"<div style="margin: 0 0 20px 0; padding: 12px 16px; background-color: #eff6ff; border: 1px solid #bfdbfe; border-radius: 8px; font-size: 14px; line-height: 20px; color: #1e40af;"><div style="font-weight: 500;">{text}</div><a href="{href}" style="color: #2563eb; font-weight: 500;">{label}</a></div>"#
        ))
    }

    /// A gray box with a numbered list, the email form of the app's `InlineCallout` holding
    /// `ChecklistItem`s. Each item is a plain-text label, escaped, and an HTML detail below it. The
    /// title icon is the inline image [`CALLOUT_ICON`], which the email attaches with
    /// `InlineImage::glyph`. Tables rather than flex, which email clients drop.
    pub fn checklist(self, title: &str, items: &[(String, String)]) -> Self {
        let rows: String = items
            .iter()
            .enumerate()
            .map(|(i, (label, detail))| {
                format!(
                    r#"<tr><td style="width: 28px; padding: 10px 0 0 0; vertical-align: top;"><div style="width: 18px; height: 18px; border: 1px solid #9ca3af; border-radius: 50%; font-size: 12px; line-height: 18px; font-weight: 500; color: #334155; text-align: center;">{}</div></td><td style="padding: 10px 0 0 0; vertical-align: top;"><div style="font-size: 14px; line-height: 20px; font-weight: 500; color: #1a1a1a;">{}</div><div style="margin-top: 2px; font-size: 14px; line-height: 20px; color: #334155;">{detail}</div></td></tr>"#,
                    i + 1,
                    html_escape(label)
                )
            })
            .collect();
        self.child(&format!(
            r#"<div style="margin: 0 0 20px 0; padding: 10px 12px; background-color: #f9fafb; border: 1px solid #e5e7eb; border-radius: 8px;"><table role="presentation" cellpadding="0" cellspacing="0" border="0" style="width: 100%;"><tr><td style="width: 24px; vertical-align: top; padding-top: 2px;"><img src="cid:glyph-{CALLOUT_ICON}" width="16" height="16" alt="" style="display: block;"></td><td style="font-size: 14px; line-height: 20px; font-weight: 500; color: #334155;">{}</td></tr></table><table role="presentation" cellpadding="0" cellspacing="0" border="0" style="width: 100%;">{rows}</table></div>"#,
            html_escape(title)
        ))
    }

    /// A command or other preformatted text in a dark monospace block, escaped.
    pub fn code(mut self, text: &str) -> Self {
        self.inner.push_str(&format!(
            r#"{CHILD}<div style="margin: 0 0 20px 0; padding: 16px; background-color: #1e293b; border-radius: 6px; overflow-x: auto;">
{CHILD}    <pre style="margin: 0; font-family: 'SFMono-Regular', Consolas, 'Liberation Mono', Menlo, monospace; font-size: 13px; line-height: 20px; color: #e2e8f0; white-space: pre-wrap; word-break: break-all;">{}</pre>
{CHILD}</div>
"#,
            html_escape(text)
        ));
        self
    }

    /// Append a fully-formed, already-indented inline block verbatim — for
    /// bespoke content (lists, tables, code blocks) the typed helpers don't
    /// cover. The caller supplies exact 28-space indentation and a trailing
    /// newline so output stays byte-identical.
    pub fn raw(mut self, html: &str) -> Self {
        self.inner.push_str(html);
        self
    }

    fn child(mut self, element: &str) -> Self {
        self.inner.push_str(CHILD);
        self.inner.push_str(element);
        self.inner.push('\n');
        self
    }
}

/// The inner `<tr>` rows of an email body, assembled section by section.
#[derive(Default)]
pub struct Body {
    sections: Vec<String>,
}

impl Body {
    pub fn new() -> Self {
        Self::default()
    }

    /// Main content section (`<!-- Main Content -->`).
    pub fn content(self, content: Content) -> Self {
        self.content_named("Main Content", content)
    }

    /// Content section with a custom HTML comment label (e.g. "Trial Recap").
    pub fn content_named(mut self, comment: &str, content: Content) -> Self {
        self.sections.push(format!(
            "{SECTION}<!-- {comment} -->\n\
             {SECTION}<tr>\n\
             {SECTION}    <td style=\"padding: 0 40px 20px 40px;\">\n\
             {inner}\
             {SECTION}    </td>\n\
             {SECTION}</tr>",
            inner = content.inner,
        ));
        self
    }

    /// Primary call-to-action button section.
    pub fn cta(mut self, href: &str, label: &str) -> Self {
        self.sections.push(format!(
            "{SECTION}<!-- CTA Button -->\n\
             {SECTION}<tr>\n\
             {SECTION}    <td align=\"center\" style=\"padding: 0 40px 30px 40px;\">\n\
             {SECTION}        <a href=\"{href}\" style=\"display: inline-block; padding: 14px 40px; background-color: #2563eb; color: #ffffff; text-decoration: none; border-radius: 6px; font-size: 16px; font-weight: 500;\">{label}</a>\n\
             {SECTION}    </td>\n\
             {SECTION}</tr>",
        ));
        self
    }

    /// "If the button doesn't work" copy-and-paste fallback link section.
    pub fn alt_link(mut self, url: &str) -> Self {
        self.sections.push(format!(
            "{SECTION}<!-- Alternative Link -->\n\
             {SECTION}<tr>\n\
             {SECTION}    <td style=\"padding: 0 40px 20px 40px;\">\n\
             {SECTION}        <p style=\"margin: 0 0 10px 0; font-size: 14px; line-height: 20px; color: #6b7280;\">If the button doesn't work, copy and paste this link into your browser:</p>\n\
             {SECTION}        <p style=\"margin: 0 0 20px 0; font-size: 14px; line-height: 20px; color: #2563eb; word-break: break-all;\">{url}</p>\n\
             {SECTION}    </td>\n\
             {SECTION}</tr>",
        ));
        self
    }

    /// Border-topped fine-print notice section with a custom comment label
    /// (e.g. "Security Notice", "Expiration Notice").
    pub fn notice(mut self, comment: &str, text: &str) -> Self {
        self.sections.push(format!(
            "{SECTION}<!-- {comment} -->\n\
             {SECTION}<tr>\n\
             {SECTION}    <td style=\"padding: 0 40px 30px 40px; border-top: 1px solid #e5e7eb;\">\n\
             {SECTION}        <p style=\"margin: 20px 0 0 0; font-size: 14px; line-height: 20px; color: #6b7280;\">{text}</p>\n\
             {SECTION}    </td>\n\
             {SECTION}</tr>",
        ));
        self
    }

    /// Join the sections with the standard blank-line separator and a trailing
    /// newline, matching the shape `render_html` wraps with the shared chrome.
    pub fn render(self) -> String {
        let mut out = self.sections.join("\n\n");
        out.push('\n');
        out
    }
}
