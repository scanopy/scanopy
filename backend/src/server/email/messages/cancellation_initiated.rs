use chrono::{DateTime, Utc};

use super::{Body, Content, Email, EmailCategory, links};
use crate::server::email::service::format_timestamp;

/// Confirms a subscription is scheduled to cancel at the end of the current
/// billing period.
pub struct CancellationInitiated<'a> {
    pub period_end: &'a str,
    /// When the license key stops working, after the period's end. `None` for
    /// a cloud plan. The billing-plan deep link is overridden by the license
    /// lock, so with a key the button goes to Settings instead.
    pub key_stops_at: Option<DateTime<Utc>>,
}

impl Email for CancellationInitiated<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        format!("Your Subscription Will End on {}", self.period_end)
    }

    fn preview(&self) -> String {
        match self.key_stops_at {
            Some(day) => format!(
                "Your license key works until {}, then your server goes read-only.",
                format_timestamp(day)
            ),
            None => "You keep your plan until then, then move to Free.".to_string(),
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts::default()))
    }

    fn campaign(&self) -> &'static str {
        "cancellation_initiated"
    }

    fn body_html(&self) -> String {
        let content = Content::new()
            .heading("Cancellation Scheduled")
            .paragraph("Hi there,");

        let (content, cta_href) = if let Some(key_stops_at) = self.key_stops_at {
            (
                content
                    .paragraph(&format!(
                        "Your Scanopy license subscription is scheduled to cancel on <strong>{}</strong>. Your license key keeps working until <strong>{}</strong>, after which your server stops accepting it and goes read-only.",
                        self.period_end,
                        format_timestamp(key_stops_at)
                    ))
                    .paragraph("Changed your mind? You can keep the subscription from your billing settings any time before it ends."),
                links::SETTINGS_BILLING,
            )
        } else {
            (
                content
                    .paragraph(&format!(
                        "Your Scanopy subscription is scheduled to cancel on <strong>{}</strong>. You'll keep your plan until then; after that your organization moves to Free.",
                        self.period_end
                    ))
                    .paragraph("Changed your mind? You can resubscribe or switch plans any time from your billing settings."),
                links::PLAN_PICKER,
            )
        };

        Body::new()
            .content(content)
            .cta(cta_href, "Manage Subscription")
            .render()
    }
}
