use chrono::{DateTime, Utc};

use super::{Body, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::service::format_timestamp;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent when a self-hosted licence renews and the organization holds an
/// air-gapped key. That key carries its expiry inside it and the customer's
/// server never contacts Scanopy, so a renewal reaches them only if someone
/// copies the new key by hand. An online key needs no such email: it picks the
/// renewal up at its next check-in.
pub struct AirgapRenewal<'a> {
    pub plan: BillingPlan,
    /// When the key now installed on their server stops working. The email names no day without
    /// it.
    pub current_key_stops_at: Option<DateTime<Utc>>,
    /// The date the replacement key runs to.
    pub renewed_through: &'a str,
}

impl Email for AirgapRenewal<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Copy your renewed Scanopy license key".to_string()
    }

    fn preview(&self) -> String {
        match self.current_key_stops_at {
            Some(day) => format!(
                "The key on your server still ends on {}. Copy the new one before then.",
                format_timestamp(day)
            ),
            None => "Copy the new key to your server before the old one ends.".to_string(),
        }
    }

    fn category(&self) -> EmailCategory {
        // Skipping this one takes the customer's server read-only.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts::plan(
            self.plan,
        )))
    }

    fn campaign(&self) -> &'static str {
        "airgap_renewal"
    }

    fn body_html(&self) -> String {
        let copy =
            "Copy the new key from Settings and set it as <strong>SCANOPY_LICENSE_KEY</strong>";
        let installed_key = match self.current_key_stops_at {
            Some(day) => format!(
                "Air-gapped keys carry their expiry inside them, so the key on your server still ends on <strong>{}</strong>. {copy} before then, or the server goes read-only.",
                format_timestamp(day)
            ),
            None => format!(
                "Air-gapped keys carry their expiry inside them, so the key on your server still ends. {copy} before it does, or the server goes read-only."
            ),
        };
        Body::new()
            .content(
                Content::new()
                    .heading("Your license has renewed")
                    .paragraph("Hi there,")
                    .paragraph(&format!(
                        "Your Scanopy {} subscription renewed and is now paid through {}.",
                        self.plan.name(),
                        self.renewed_through
                    ))
                    .paragraph(&installed_key),
            )
            .cta(links::SETTINGS_BILLING, "Copy your new key")
            .render()
    }
}
