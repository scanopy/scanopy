use chrono::{DateTime, Utc};

use super::{Body, Content, Email, EmailAttachment, EmailCategory, links};
use crate::server::email::service::{format_cents, format_timestamp};

/// The receipt for a paid invoice: a first purchase, a plan change or a renewal. The authoritative
/// amount lives in the Stripe invoice itself (attached as a PDF, or linked via its hosted URL when the
/// PDF isn't ready) — we never re-render line items here, because a
/// hand-built table doesn't reconcile once discounts, account credits, or
/// pause credits land as separate Stripe lines. The plain-text total we show
/// is `amount_paid`, which already reflects all of those.
pub struct UsageSummary<'a> {
    pub period: &'a str,
    pub invoice_date: DateTime<Utc>,
    /// Marked paid by hand, so the customer wasn't charged through Stripe.
    pub paid_outside_stripe: bool,
    pub total_cents: i64,
    pub currency: &'a str,
    pub invoice_id: &'a str,
    /// When the subscription next bills. `None` when it won't: a cancellation is scheduled.
    pub next_charge_at: Option<DateTime<Utc>>,
    /// The invoice PDF, fetched before send. When present it's attached and
    /// the body points the reader at the attachment.
    pub attachment: Option<EmailAttachment>,
    /// Stripe's hosted invoice page — the fallback CTA when the PDF couldn't
    /// be attached in time.
    pub hosted_invoice_url: Option<&'a str>,
}

impl UsageSummary<'_> {
    /// How much was paid, how and when, with no full stop.
    fn payment(&self) -> String {
        let amount = format_cents(self.total_cents, self.currency);
        let date = format_timestamp(self.invoice_date);
        if self.paid_outside_stripe {
            format!("We recorded your payment of {amount} on {date}")
        } else {
            format!("You were charged {amount} on {date}")
        }
    }
}

impl Email for UsageSummary<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        format!("Your {} Invoice", self.period)
    }

    fn preview(&self) -> String {
        format!("{}.", self.payment())
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts {
            amount_cents: Some(self.total_cents),
            currency: Some(self.currency.to_string()),
            charge_date: Some(self.invoice_date),
            invoice_id: Some(self.invoice_id.to_string()),
            ..Default::default()
        }))
    }

    fn campaign(&self) -> &'static str {
        "usage_summary"
    }

    fn body_html(&self) -> String {
        let invoice_pointer = if self.attachment.is_some() {
            "Your full itemized invoice is attached to this email as a PDF."
        } else {
            "Your full itemized invoice is available from Stripe — use the button below to view it."
        };

        let mut content = Content::new()
            .heading("Billing summary")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "{} for your Scanopy subscription ({}).",
                self.payment(),
                self.period
            ))
            .paragraph(invoice_pointer);
        if let Some(next_charge_at) = self.next_charge_at {
            let date = format_timestamp(next_charge_at);
            content = content.paragraph(&format!(
                "Your next charge is on {date}. To change plans or cancel, open Billing in Settings before then."
            ));
        }
        content = content.raw(
r#"                            <p style="margin: 0; font-size: 14px; line-height: 20px; color: #6b7280;">Questions? Please reach out to <a href="mailto:billing@scanopy.net" style="color: #2563eb; text-decoration: none;">billing@scanopy.net</a></p>
"#,
            );

        // When the PDF couldn't be attached, fall back to linking Stripe's
        // hosted invoice page; otherwise send the reader to the Billing tab.
        let (cta_href, cta_label) = match self.hosted_invoice_url {
            Some(url) if self.attachment.is_none() => (url.to_string(), "View Invoice"),
            _ => (links::SETTINGS_BILLING.to_string(), "View Billing"),
        };

        Body::new()
            .content(content)
            .cta(&cta_href, cta_label)
            .render()
    }

    fn attachments(&self) -> Vec<EmailAttachment> {
        self.attachment
            .as_ref()
            .map(|a| {
                vec![EmailAttachment {
                    filename: a.filename.clone(),
                    content_type: a.content_type.clone(),
                    bytes: a.bytes.clone(),
                }]
            })
            .unwrap_or_default()
    }
}
