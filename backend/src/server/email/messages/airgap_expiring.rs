use chrono::{DateTime, Utc};

use super::{Body, ComingCharge, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::{BillingPlan, INVOICE_PAYMENT_GRACE_DAYS};
use crate::server::email::service::format_timestamp;
use crate::server::license::mint::{KEY_DAYS_PAST_PAID_THROUGH, key_stops_at};
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent before the paid period of an air-gapped key ends. Their server never contacts Scanopy, so without this the
/// first they hear of the renewal is the charge. It is also the only moment
/// their plan is about to become changeable: leaving an air-gapped key is
/// refused while the current key still has time to run.
pub struct AirgapExpiring {
    pub plan: BillingPlan,
    /// The end of the period the installed key was minted for. The key stops working after it, so a
    /// renewed key is ready to copy in time.
    pub paid_through: DateTime<Utc>,
    /// `None` when the subscription doesn't renew: it is set to cancel, or a trial has no way to
    /// pay. For an org billed by sent invoice, the renewed key is ready the day the invoice is sent
    /// and runs until its unpaid grace ends, counted from the due date.
    pub renewal: Option<ComingCharge>,
}

impl Email for AirgapExpiring {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::AirGapKeyExpiring)
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy license key expires {}",
            format_timestamp(key_stops_at(self.paid_through))
        )
    }

    fn preview(&self) -> String {
        match &self.renewal {
            Some(charge) if charge.bills_by_invoice => format!(
                "{} A renewed key is ready to copy from Settings that day.",
                charge.notice()
            ),
            Some(charge) => format!("{} Copy the renewed key then.", charge.notice()),
            None => format!(
                "Your subscription ends on {} and doesn't renew. Open Billing in Settings before then to keep your server running.",
                format_timestamp(self.paid_through)
            ),
        }
    }

    fn category(&self) -> EmailCategory {
        // Missing this one means an unexpected charge, or a server that goes
        // read-only with no warning.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(match &self.renewal {
            Some(charge) => charge.facts(),
            None => super::BillingFacts::plan(self.plan),
        }))
    }

    fn campaign(&self) -> &'static str {
        "airgap_expiring"
    }

    fn body_html(&self) -> String {
        let mut content = Content::new()
            .heading("Your license key expires soon")
            .paragraph("Hi there,");
        let key_stops = format!(
            "The air-gapped key on your server stops working on <strong>{}</strong>.",
            format_timestamp(key_stops_at(self.paid_through))
        );
        let plan = self.plan.name();
        content = match &self.renewal {
            None => content.paragraph(&format!(
                "{key_stops} Your {plan} subscription ends on {ends_on} and doesn't renew, so no renewed key follows and your server goes read-only. To keep it running, open Billing in Settings before {ends_on}.",
                ends_on = format_timestamp(self.paid_through)
            )),
            Some(charge) => {
                let renews_on = charge.date();
                // An invoice org's renewal is an invoice to pay, not a charge, so the email names the
                // invoice and how long the renewed key runs before it is paid.
                let renewal = if charge.bills_by_invoice {
                    format!(
                        "{key_stops} Your {plan} subscription renews on {renews_on}. A renewed key is ready to copy from Settings then, and it works until {} days after the invoice's due date. Once the invoice is overdue, no new key is issued until it is paid.",
                        INVOICE_PAYMENT_GRACE_DAYS + KEY_DAYS_PAST_PAID_THROUGH
                    )
                } else {
                    format!(
                        "{key_stops} Your {plan} subscription renews on {renews_on}, and a renewed key is ready to copy from Settings once it does."
                    )
                };
                content
                    .paragraph(&renewal)
                    .paragraph(&charge.explained())
                    .paragraph(&format!(
                        "From {renews_on} you can also switch to an online key, which picks up renewals by itself, so there is nothing to copy by hand again."
                    ))
            }
        };

        Body::new()
            .content(content)
            .cta(links::SETTINGS_BILLING, "Open Billing")
            .render()
    }
}
