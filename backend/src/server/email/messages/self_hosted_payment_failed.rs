use super::{Body, Content, Email, EmailCategory, links};

/// Sent instead of the cloud payment-failed email when the organization is on
/// a self-hosted plan, for every failed attempt. The last ones can come after
/// the key stopped. What breaks for these customers is their own server, not
/// their access to Scanopy Cloud, so the copy says when the key stops working
/// rather than talking about account access.
pub struct SelfHostedPaymentFailed<'a> {
    /// The date the key stops working and the server turns read-only.
    pub key_stops: &'a str,
    /// That date has passed.
    pub stopped: bool,
    /// Air-gapped keys need a fresh copy by hand once payment is fixed; online
    /// keys pick the renewal up on their own.
    pub air_gapped: bool,
}

impl Email for SelfHostedPaymentFailed<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        if self.stopped {
            "Your Scanopy license key has stopped working".to_string()
        } else {
            "Your Scanopy license key will stop working".to_string()
        }
    }

    fn preview(&self) -> String {
        if self.stopped {
            format!(
                "Your payment didn't go through. Your key stopped working on {}.",
                self.key_stops
            )
        } else {
            format!(
                "Your payment didn't go through. Your key works until {}.",
                self.key_stops
            )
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
        let key = if self.stopped {
            format!(
                "Your key stopped working on <strong>{}</strong>, so your server is read-only.",
                self.key_stops
            )
        } else {
            format!(
                "Your key works until <strong>{}</strong>. After that, your server stops accepting it and goes read-only.",
                self.key_stops
            )
        };
        let mut content = Content::new()
            .heading("We could not take your payment")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "The payment for your Scanopy license did not go through. {key}"
            ))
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
