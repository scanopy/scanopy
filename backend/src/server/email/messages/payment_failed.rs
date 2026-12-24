use super::{Body, Content, Email, EmailCategory, links};

/// Sent when a payment fails: prompts the user to update their payment method to
/// avoid service interruption.
pub struct PaymentFailed;

impl Email for PaymentFailed {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Payment Failed - Action Required".to_string()
    }

    fn preview(&self) -> String {
        "Update your payment method to keep your subscription running.".to_string()
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts::default()))
    }

    fn campaign(&self) -> &'static str {
        "payment_failed"
    }

    fn body_html(&self) -> String {
        Body::new()
            .content(
                Content::new()
                    .heading("Payment Failed")
                    .paragraph("Hi there,")
                    .paragraph("Your recent payment for Scanopy failed. Please update your payment method to avoid service interruption.")
                    .paragraph("If you believe this is an error, check with your bank or try a different payment method."),
            )
            .cta(links::SETTINGS_BILLING, "Update Payment Method")
            .render()
    }
}
