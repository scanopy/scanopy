use chrono::{DateTime, Utc};

use super::compose::html_escape;
use super::{Body, Content, Email, EmailCategory};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::service::{format_cents, format_timestamp};
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Confirms that a self-hosted licence invoice has been sent, and that the
/// licence key keeps working while the buyer's finance team pays it. Stripe
/// mails the invoice document itself; this one carries the licence context and
/// links to the same hosted invoice.
pub struct InvoiceIssued<'a> {
    pub plan: BillingPlan,
    pub amount_cents: i64,
    pub currency: &'a str,
    pub invoice_id: &'a str,
    pub due_date: Option<DateTime<Utc>>,
    /// Purchase order number printed on the invoice, when the buyer gave one.
    pub po_number: Option<&'a str>,
    /// Stripe's hosted invoice page, or the billing tab as a fallback.
    pub cta_href: &'a str,
}

impl Email for InvoiceIssued<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy invoice: {} due {}",
            format_cents(self.amount_cents, self.currency),
            self.due_date.map(format_timestamp).unwrap_or_default()
        )
    }

    fn preview(&self) -> String {
        let po = self
            .po_number
            .map_or_else(String::new, |po| format!(" for purchase order {po}"));
        format!(
            "{} invoice{po}. Your license key keeps working while payment is pending.",
            self.plan.name()
        )
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts {
            plan: Some(self.plan),
            amount_cents: Some(self.amount_cents),
            currency: Some(self.currency.to_string()),
            charge_date: self.due_date,
            invoice_id: Some(self.invoice_id.to_string()),
            ..Default::default()
        }))
    }

    fn campaign(&self) -> &'static str {
        "invoice_issued"
    }

    fn body_html(&self) -> String {
        let mut content = Content::new()
            .heading("Your invoice is on its way")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "We've sent an invoice for {} of {}, payable by {}.",
                self.plan.name(),
                format_cents(self.amount_cents, self.currency),
                self.due_date.map(format_timestamp).unwrap_or_default()
            ));

        if let Some(po_number) = self.po_number {
            content = content.paragraph(&format!(
                "It carries your purchase order number, {}.",
                html_escape(po_number)
            ));
        }

        content = content
            .paragraph("Your license key continues working while the invoice is awaiting payment.");

        Body::new()
            .content(content)
            .cta(self.cta_href, "View Invoice")
            .render()
    }
}
