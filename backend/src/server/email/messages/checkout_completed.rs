use chrono::{DateTime, Utc};

use super::{Body, Content, Email, EmailCategory, links, price_and_renewal};
use crate::server::{
    billing::types::base::BillingPlan, shared::types::metadata::TypeMetadataProvider,
};

/// Sent when a checkout completes: welcomes the user to their newly active paid
/// plan.
pub struct CheckoutCompleted {
    pub plan: BillingPlan,
    pub renews_at: Option<DateTime<Utc>>,
}

impl Email for CheckoutCompleted {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        format!("Welcome to Scanopy {}", self.plan.name())
    }

    fn preview(&self) -> String {
        format!("Your {} subscription is active.", self.plan.name())
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(
            super::BillingFacts::plan_charge(&self.plan, self.renews_at),
        ))
    }

    fn campaign(&self) -> &'static str {
        "checkout_completed"
    }

    fn body_html(&self) -> String {
        let mut content = Content::new()
            .heading(&format!("You're On Scanopy {}", self.plan.name()))
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Your subscription to <strong>{}</strong> is active. Thanks for picking Scanopy — we're glad to have you.",
                self.plan.name()
            ));
        if let Some(price) = price_and_renewal(&self.plan, self.renews_at) {
            content = content.paragraph(&price);
        }
        Body::new()
            .content(content)
            .cta(links::APP_HOME, "Open Scanopy")
            .render()
    }
}
