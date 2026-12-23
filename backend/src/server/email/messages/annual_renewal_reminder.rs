use super::{Body, ComingCharge, Content, Email, EmailCategory, links};
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent 30 days before an annual subscription or self-hosted license renews, so the owner can
/// change or cancel the plan before the charge.
#[derive(Clone)]
pub struct AnnualRenewalReminder {
    pub charge: ComingCharge,
}

impl Email for AnnualRenewalReminder {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::AnnualRenewalReminder)
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy {} plan renews on {}",
            self.charge.plan.name(),
            self.charge.date()
        )
    }

    fn preview(&self) -> String {
        format!(
            "{} Change or cancel your plan in Settings before then.",
            self.charge.notice()
        )
    }

    fn category(&self) -> EmailCategory {
        // A renewal charge with no warning is what this email exists to prevent.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(self.charge.facts()))
    }

    fn campaign(&self) -> &'static str {
        "annual_renewal_reminder"
    }

    fn body_html(&self) -> String {
        let renews_at = self.charge.date();
        let content = Content::new()
            .heading("Your annual plan renews soon")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Your {} subscription renews automatically on <strong>{renews_at}</strong>.",
                self.charge.plan.name()
            ))
            .paragraph(&self.charge.explained())
            .paragraph(&format!(
            "To change plans or cancel, open Billing in Settings before {renews_at}. If you cancel, you keep your plan until that date and aren't charged again."
        ));

        Body::new()
            .content(content)
            .cta(links::SETTINGS_BILLING, "Manage your plan")
            .render()
    }
}
