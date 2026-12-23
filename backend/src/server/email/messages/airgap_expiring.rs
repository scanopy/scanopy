use chrono::{DateTime, Utc};

use super::{Body, ChargeAmount, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::service::format_timestamp;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent before a self-hosted licence renews, to an organization holding an
/// air-gapped key. Their server never contacts Scanopy, so without this the
/// first they hear of the renewal is the charge. It is also the only moment
/// their plan is about to become changeable: leaving an air-gapped key is
/// refused while the current key still has time to run.
pub struct AirgapExpiring<'a> {
    pub plan: BillingPlan,
    /// The date the key installed on their server stops working.
    pub key_expires: &'a str,
    /// The date the subscription renews and bills.
    pub renews_at: DateTime<Utc>,
    pub charge: ChargeAmount,
    /// The org pays by sent invoice: the renewal invoice is sent on `renews_at`, and the
    /// renewed key, ready that day, runs until 30 days after its due date.
    pub bills_by_invoice: bool,
}

impl Email for AirgapExpiring<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::AirGapKeyExpiring)
    }

    fn subject(&self) -> String {
        format!("Your Scanopy license key expires {}", self.key_expires)
    }

    fn preview(&self) -> String {
        if self.bills_by_invoice {
            format!(
                "{} A renewed key is ready to copy from Settings that day.",
                self.charge.notice(self.renews_at, true)
            )
        } else {
            format!(
                "{} Copy the renewed key then.",
                self.charge.notice(self.renews_at, false)
            )
        }
    }

    fn category(&self) -> EmailCategory {
        // Missing this one means an unexpected charge, or a server that goes
        // read-only with no warning.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(
            self.charge.facts(self.plan, self.renews_at),
        ))
    }

    fn campaign(&self) -> &'static str {
        "airgap_expiring"
    }

    fn body_html(&self) -> String {
        // An invoice org's renewal is an invoice to pay, not a charge, so the email names the
        // invoice and how long the renewed key runs before it is paid.
        let renewal = if self.bills_by_invoice {
            format!(
                "The air-gapped key on your server stops working on <strong>{}</strong>. Your {} subscription renews on {}. A renewed key is ready to copy from Settings then, valid until 30 days after the invoice's due date. Once the invoice is overdue, no new key is issued until it is paid.",
                self.key_expires,
                self.plan.name(),
                format_timestamp(self.renews_at)
            )
        } else {
            format!(
                "The air-gapped key on your server stops working on <strong>{}</strong>. Your {} subscription renews on {}, and a renewed key is ready to copy from Settings once it does.",
                self.key_expires,
                self.plan.name(),
                format_timestamp(self.renews_at)
            )
        };
        let content = Content::new()
            .heading("Your license key expires soon")
            .paragraph("Hi there,")
            .paragraph(&renewal)
            .paragraph(&self.charge.explained(self.renews_at, self.bills_by_invoice))
            .paragraph(&format!(
                "From {} you can also switch to an online key, which picks up renewals by itself, so there is nothing to copy by hand again.",
                format_timestamp(self.renews_at)
            ));

        Body::new()
            .content(content)
            .cta(links::SETTINGS_BILLING, "Open your license settings")
            .render()
    }
}
