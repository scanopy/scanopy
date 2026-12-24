use super::{Body, Content, Email, EmailCategory};

/// Confirms to the user that their subscription has been paused. Fired by the
/// email subscriber on `BillingOperation::Paused`.
pub struct SubscriptionPaused<'a> {
    pub resumes_at: &'a str,
}

impl Email for SubscriptionPaused<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Your Scanopy Subscription is Paused".to_string()
    }

    fn preview(&self) -> String {
        format!("No charges until {}, or until you resume.", self.resumes_at)
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts::default()))
    }

    fn campaign(&self) -> &'static str {
        "subscription_paused"
    }

    fn body_html(&self) -> String {
        Body::new()
            .content(
                Content::new()
                    .heading("Your subscription is paused")
                    .paragraph("Hi there,")
                    .paragraph(&format!(
                        "Your subscription is paused until {}, or until you click <strong>Resume now</strong> in your billing settings. We won't bill you while you're paused — when you resume, a credit for the days you paused will be applied to your next invoice.",
                        self.resumes_at
                    )),
            )
            .render()
    }
}
