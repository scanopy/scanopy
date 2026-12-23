use super::{Body, Content, Email, EmailCategory};

/// Confirms to the user that a payment method was added to their account.
pub struct PaymentMethodAdded;

impl Email for PaymentMethodAdded {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Payment Method Added".to_string()
    }

    fn preview(&self) -> String {
        "No action needed if you added it.".to_string()
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts::default()))
    }

    fn campaign(&self) -> &'static str {
        "payment_method_added"
    }

    fn body_html(&self) -> String {
        Body::new()
            .content(
                Content::new()
                    .heading("Payment Method Added")
                    .paragraph("Hi there,")
                    .paragraph("A payment method has been added to your Scanopy account."),
            )
            .render()
    }
}
