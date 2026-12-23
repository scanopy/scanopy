use chrono::{DateTime, Utc};

use super::{Body, ChargeAmount, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::service::format_timestamp;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent 30 days before an annual subscription or self-hosted license renews, so the owner can
/// change or cancel the plan before the charge.
pub struct AnnualRenewalReminder {
    pub plan: BillingPlan,
    /// The date the subscription renews and bills.
    pub renews_at: DateTime<Utc>,
    pub charge: ChargeAmount,
    /// The org pays by sent invoice: nothing is charged on `renews_at`, an invoice is sent.
    pub bills_by_invoice: bool,
}

impl Email for AnnualRenewalReminder {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::AnnualRenewalReminder)
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy {} plan renews on {}",
            self.plan.name(),
            format_timestamp(self.renews_at)
        )
    }

    fn preview(&self) -> String {
        format!(
            "{} Change or cancel your plan in Settings before then.",
            self.charge.notice(self.renews_at, self.bills_by_invoice)
        )
    }

    fn category(&self) -> EmailCategory {
        // A renewal charge with no warning is what this email exists to prevent.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(
            self.charge.facts(self.plan, self.renews_at),
        ))
    }

    fn campaign(&self) -> &'static str {
        "annual_renewal_reminder"
    }

    fn body_html(&self) -> String {
        let renews_at = format_timestamp(self.renews_at);
        let content = Content::new()
            .heading("Your annual plan renews soon")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Your {} subscription renews automatically on <strong>{renews_at}</strong>.",
                self.plan.name()
            ))
            .paragraph(&self.charge.explained(self.renews_at, self.bills_by_invoice))
            .paragraph(&format!(
            "To change plans or cancel, open Billing in Settings before {renews_at}. If you cancel, you keep your plan until that date and aren't charged again."
        ));

        Body::new()
            .content(content)
            .cta(links::SETTINGS_BILLING, "Manage your plan")
            .render()
    }
}
