use chrono::{DateTime, Utc};

use super::compose::html_escape;
use super::{Body, Content, Email, EmailCategory};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::service::{format_cents, format_timestamp};
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// A sent licence invoice passed its due date unpaid.
///
/// Distinct from [`super::SelfHostedPaymentFailed`], which tells a card
/// customer we could not take their payment and will retry: nobody attempted
/// a charge here, and the buyer's finance team is the one holding the bill.
/// The key keeps working for a grace period, so this names the date it stops
/// rather than treating the due date as a cut-off.
pub struct InvoiceOverdue<'a> {
    pub plan: BillingPlan,
    pub amount_cents: i64,
    pub currency: &'a str,
    pub invoice_id: &'a str,
    pub due_date: Option<DateTime<Utc>>,
    /// When the license key stops working. The email names no day without it.
    pub key_stops_at: Option<DateTime<Utc>>,
    /// Purchase order number printed on the invoice, when the buyer gave one.
    pub po_number: Option<&'a str>,
    /// Stripe's hosted invoice page, or the billing tab as a fallback.
    pub cta_href: &'a str,
}

impl Email for InvoiceOverdue<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy invoice of {} is overdue",
            format_cents(self.amount_cents, self.currency)
        )
    }

    fn preview(&self) -> String {
        match self.key_stops_at {
            Some(day) => format!(
                "Your license key stops working on {} unless it's paid.",
                format_timestamp(day)
            ),
            None => "Your license key stops working unless it's paid.".to_string(),
        }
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
        "invoice_overdue"
    }

    fn body_html(&self) -> String {
        let mut content = Content::new()
            .heading("Your invoice is overdue")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "The invoice for {} of {} was due on {} and we have not received payment.",
                self.plan.name(),
                format_cents(self.amount_cents, self.currency),
                self.due_date.map(format_timestamp).unwrap_or_default()
            ));

        if let Some(po_number) = self.po_number {
            content = content.paragraph(&format!(
                "It was raised against purchase order number {}.",
                html_escape(po_number)
            ));
        }

        content = content.paragraph(&match self.key_stops_at {
            Some(day) => format!(
                "Your license key still works until <strong>{}</strong>. After that your servers stop accepting it and go read-only.",
                format_timestamp(day)
            ),
            None => "If it stays unpaid, your license key stops working and your servers go read-only.".to_string(),
        });

        Body::new()
            .content(content)
            .cta(self.cta_href, "Pay Invoice")
            .render()
    }
}
