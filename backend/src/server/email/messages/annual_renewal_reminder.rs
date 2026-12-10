use super::{Body, Content, Email, EmailCategory, links};

/// Sent 30 days before an annual subscription or self-hosted license renews, so the owner can
/// change or cancel the plan before the charge.
pub struct AnnualRenewalReminder<'a> {
    pub plan_name: &'a str,
    /// The date the subscription renews and bills.
    pub renews_at: &'a str,
    /// The plan's yearly base price, formatted, e.g. "$4,000.00".
    pub amount: &'a str,
}

impl Email for AnnualRenewalReminder<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::AnnualRenewalReminder)
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy {} plan renews on {}",
            self.plan_name, self.renews_at
        )
    }

    fn preview(&self) -> String {
        format!(
            "We'll charge {} plus applicable taxes on {}. Change or cancel your plan in Settings before then.",
            self.amount, self.renews_at
        )
    }

    fn category(&self) -> EmailCategory {
        // A renewal charge with no warning is what this email exists to prevent.
        EmailCategory::Billing
    }

    fn campaign(&self) -> &'static str {
        "annual_renewal_reminder"
    }

    fn body_html(&self) -> String {
        let content = Content::new()
            .heading("Your annual plan renews in 30 days")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Your {} subscription renews automatically on <strong>{}</strong>, at its base price of {} for the year, plus applicable taxes.",
                self.plan_name, self.renews_at, self.amount
            ))
            .paragraph(&format!(
                "To change plans or cancel, open Billing in Settings before {}. If you cancel, you keep your plan until that date and aren't charged again.",
                self.renews_at
            ));

        Body::new()
            .content(content)
            .cta(links::SETTINGS_BILLING, "Manage your plan")
            .render()
    }
}
