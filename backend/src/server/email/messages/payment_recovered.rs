use super::{Body, Content, Email, EmailCategory};
use crate::server::email::service::format_cents;

/// Tells the user a previously failed payment has gone through and their
/// subscription is active again.
pub struct PaymentRecovered {
    pub amount_cents: i64,
}

impl Email for PaymentRecovered {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Your Payment is Back On Track".to_string()
    }

    fn preview(&self) -> String {
        format!(
            "Your payment of {} went through. No action needed.",
            format_cents(self.amount_cents, "usd")
        )
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts {
            plan: None,
            amount_cents: Some(self.amount_cents),
            plan_price_cents: None,
            currency: Some("usd".to_string()),
            charge_date: None,
            invoice_id: None,
        }))
    }

    fn campaign(&self) -> &'static str {
        "payment_recovered"
    }

    fn body_html(&self) -> String {
        Body::new()
            .content(
                Content::new()
                    .heading("Payment Recovered")
                    .paragraph("Hi there,")
                    .paragraph(&format!(
                        "Your previously failed payment of {} has gone through. Your subscription is active again — no action needed on your end.",
                        format_cents(self.amount_cents, "usd")
                    ))
                    .paragraph("Thanks for being a Scanopy customer."),
            )
            .render()
    }
}
