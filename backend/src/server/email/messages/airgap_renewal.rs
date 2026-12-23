use super::{Body, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent when a self-hosted licence renews and the organization holds an
/// air-gapped key. That key carries its expiry inside it and the customer's
/// server never contacts Scanopy, so a renewal reaches them only if someone
/// copies the new key by hand. An online key needs no such email: it picks the
/// renewal up at its next check-in.
pub struct AirgapRenewal<'a> {
    pub plan: BillingPlan,
    /// The date the key now installed on their server stops working.
    pub current_key_expires: &'a str,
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
        format!(
            "The key on your server still ends on {}. Copy the new one before then.",
            self.current_key_expires
        )
    }

    fn category(&self) -> EmailCategory {
        // Skipping this one takes the customer's server read-only.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts {
            plan: Some(self.plan),
            ..Default::default()
        }))
    }

    fn campaign(&self) -> &'static str {
        "airgap_renewal"
    }

    fn body_html(&self) -> String {
        Body::new()
            .content(
                Content::new()
                    .heading("Your license has renewed")
                    .paragraph("Hi there,")
                    .paragraph(&format!(
                        "Your Scanopy {} subscription renewed and is now paid through {}.",
                        self.plan.name(), self.renewed_through
                    ))
                    .paragraph(&format!(
                        "Air-gapped keys carry their expiry inside them, so the key on your server still ends on <strong>{}</strong>. Copy the new key from Settings and set it as <strong>SCANOPY_LICENSE_KEY</strong> before then, or the server goes read-only.",
                        self.current_key_expires
                    )),
            )
            .cta(links::SETTINGS_BILLING, "Copy your new key")
            .render()
    }
}
