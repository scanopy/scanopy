use super::{Body, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Tells a self-hosted buyer their licence is back after they settled the
/// invoice we had written off. Fired by the email subscriber on
/// `BillingOperation::LicenseResumed`.
///
/// Air-gapped holders need a second step: their key carries its own expiry, so
/// a resumed date on the server changes nothing until they copy the new key.
pub struct SelfHostedLicenseResumed<'a> {
    pub plan: BillingPlan,
    pub resumes_through: &'a str,
    pub air_gapped: bool,
}

impl Email for SelfHostedLicenseResumed<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Your Scanopy License is Active Again".to_string()
    }

    fn preview(&self) -> String {
        let next = if self.air_gapped {
            "Copy the new key to your server."
        } else {
            "Your server picks it up at its next check-in."
        };
        format!("Your license runs through {}. {next}", self.resumes_through)
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts {
            plan: Some(self.plan),
            ..Default::default()
        }))
    }

    fn campaign(&self) -> &'static str {
        "self_hosted_license_resumed"
    }

    fn body_html(&self) -> String {
        let mut content = Content::new()
            .heading("Your license is back")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Thank you for settling your invoice. Your {} plan is active again, and your license runs through {}.",
                self.plan.name(), self.resumes_through
            ));

        content = if self.air_gapped {
            content.paragraph(
                "You are using an air-gapped key, which carries its own expiry date. Copy the new key from Settings and install it on your server, or it will keep running to the old date.",
            )
        } else {
            content.paragraph(
                "Your server picks this up on its own at its next check-in, within a few hours. Nothing to install.",
            )
        };

        content = content.paragraph(&format!(
            "Your next invoice is due when this term ends on {}, payable within 30 days as before.",
            self.resumes_through
        ));

        Body::new()
            .content(content)
            .cta(links::SETTINGS_BILLING, "View license")
            .render()
    }
}
