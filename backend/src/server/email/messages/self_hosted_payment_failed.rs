use super::{Body, Content, Email, EmailCategory, links};
use crate::server::email::service::format_timestamp;
use chrono::{DateTime, Utc};

/// Sent instead of the cloud payment-failed email when the organization is on
/// a self-hosted plan, for every failed attempt. The last ones can come after
/// the key stopped. What breaks for these customers is their own server, not
/// their access to Scanopy Cloud, so the copy says when the key stops working
/// rather than talking about account access.
pub struct SelfHostedPaymentFailed {
    /// When the key stops working and the server turns read-only. The email names no day without it.
    pub key_stops_at: Option<DateTime<Utc>>,
    /// When the email is sent, which can be after the key stopped.
    pub now: DateTime<Utc>,
    /// Air-gapped keys need a fresh copy by hand once payment is fixed; online
    /// keys pick the renewal up on their own.
    pub air_gapped: bool,
}

impl SelfHostedPaymentFailed {
    fn has_stopped(&self) -> bool {
        self.key_stops_at.is_some_and(|at| at <= self.now)
    }
}

impl Email for SelfHostedPaymentFailed {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        if self.has_stopped() {
            "Your Scanopy license key has stopped working".to_string()
        } else {
            "Your Scanopy license key will stop working".to_string()
        }
    }

    fn preview(&self) -> String {
        let failed = "Your payment didn't go through.";
        match self.key_stops_at.map(format_timestamp) {
            Some(day) if self.has_stopped() => {
                format!("{failed} Your key stopped working on {day}.")
            }
            Some(day) => format!("{failed} Your key works until {day}."),
            None => failed.to_string(),
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts::default()))
    }

    fn campaign(&self) -> &'static str {
        "self_hosted_payment_failed"
    }

    fn body_html(&self) -> String {
        let failed = "The payment for your Scanopy license did not go through.";
        let opening = match self.key_stops_at.map(format_timestamp) {
            Some(day) if self.has_stopped() => format!(
                "{failed} Your key stopped working on <strong>{day}</strong>, so your server is read-only."
            ),
            Some(day) => format!(
                "{failed} Your key works until <strong>{day}</strong>. After that, your server stops accepting it and goes read-only."
            ),
            None => failed.to_string(),
        };
        let mut content = Content::new()
            .heading("We could not take your payment")
            .paragraph("Hi there,")
            .paragraph(&opening)
            .paragraph("Update your payment method in Settings and we will retry the charge.");

        content = if self.air_gapped {
            content.paragraph(
                "You are using an air-gapped key. Once the payment succeeds, copy the new key from Settings and set it on your server.",
            )
        } else {
            content.paragraph(
                "Once the payment succeeds your server picks up the new license on its own, within a few hours.",
            )
        };

        Body::new()
            .content(content)
            .cta(links::SETTINGS_BILLING, "Update payment method")
            .render()
    }
}
