use super::{Body, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::service::format_cents;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent when a plan change leaves the customer owing nothing: Stripe credits
/// the unused part of what they already paid, and the credit comes off their
/// next renewal. The invoice exists, so without this they would hear nothing,
/// or worse, be told to pay a negative amount.
pub struct InvoiceCredited<'a> {
    pub plan: BillingPlan,
    pub credit_cents: i64,
    pub currency: &'a str,
    pub invoice_id: &'a str,
}

impl Email for InvoiceCredited<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy account has a {} credit",
            format_cents(self.credit_cents, self.currency)
        )
    }

    fn preview(&self) -> String {
        format!(
            "Your move to {} left {} unused. Nothing to pay now.",
            self.plan.name(),
            format_cents(self.credit_cents, self.currency)
        )
    }

    fn category(&self) -> EmailCategory {
        // Money owed to the customer: never suppressed.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts {
            plan: Some(self.plan),
            amount_cents: Some(-self.credit_cents),
            plan_price_cents: None,
            currency: Some(self.currency.to_string()),
            charge_date: None,
            invoice_id: Some(self.invoice_id.to_string()),
        }))
    }

    fn campaign(&self) -> &'static str {
        "invoice_credited"
    }

    fn body_html(&self) -> String {
        Body::new()
            .content(
                Content::new()
                    .heading("Nothing to pay")
                    .paragraph("Hi there,")
                    .paragraph(&format!(
                        "Your move to {} left {} unused, held as credit against your next renewal. There is nothing to pay now.",
                        self.plan.name(), format_cents(self.credit_cents, self.currency)
                    )),
            )
            .cta(links::SETTINGS_BILLING, "View Billing")
            .render()
    }
}
