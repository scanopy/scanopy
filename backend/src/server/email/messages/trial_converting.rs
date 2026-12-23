use chrono::{DateTime, Utc};

use super::{Body, ChargeAmount, Content, Email, EmailCategory, links, trial_extension_offer};
use crate::server::{
    billing::types::base::BillingPlan, email::service::format_timestamp,
    shared::types::metadata::TypeMetadataProvider,
};

/// Sent 7 days before a trial with a way to pay ends: names the first charge and its date, so the
/// owner can change or cancel the plan before it. A trial with no way to pay gets `TrialEnding` or
/// `SelfHostedTrialEnding` instead.
pub struct TrialConverting {
    pub plan: BillingPlan,
    /// The trial's end, when the subscription starts and bills.
    pub converts_at: DateTime<Utc>,
    pub charge: ChargeAmount,
    /// The org pays by sent invoice: nothing is charged on `converts_at`, an invoice is sent.
    pub bills_by_invoice: bool,
    /// The org has not used its one self-serve extension, so the email offers it.
    pub can_extend: bool,
    /// Set for a self-hosted plan.
    pub license: Option<ConvertingLicense>,
}

/// The license key of a self-hosted trial that converts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConvertingLicense {
    /// A server has checked in with the org's key, or the key is air-gapped and can't. When no
    /// server has, the email points to the install.
    pub server_connected: bool,
    /// An air-gapped key covers the trial and no more: after the first payment the server needs a
    /// new key, downloaded from Scanopy Cloud.
    pub air_gapped: bool,
}

impl Email for TrialConverting {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::TrialConverting)
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy {} plan starts on {}",
            self.plan.name(),
            format_timestamp(self.converts_at)
        )
    }

    fn preview(&self) -> String {
        let charge = self.charge.notice(self.converts_at, self.bills_by_invoice);
        format!("{charge} Change or cancel your plan in Settings before then.")
    }

    fn category(&self) -> EmailCategory {
        // A first charge with no warning is what this email exists to prevent.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(
            self.charge.facts(self.plan, self.converts_at),
        ))
    }

    fn campaign(&self) -> &'static str {
        if self.license.is_some() {
            "self_hosted_trial_ending_has_payment"
        } else {
            "trial_ending_has_payment"
        }
    }

    fn body_html(&self) -> String {
        let date = format_timestamp(self.converts_at);
        let mut content = Content::new()
            .heading("Your trial ends soon")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Your trial ends on <strong>{date}</strong>. Your {} subscription starts then.",
                self.plan.name(),
            ))
            .paragraph(
                &self
                    .charge
                    .explained(self.converts_at, self.bills_by_invoice),
            );
        content = content.paragraph(&format!(
            "To change plans or cancel, open Billing in Settings before {date}. If you cancel, you aren't charged."
        ));
        if self.can_extend {
            content = content.paragraph(&trial_extension_offer());
        }

        let (cta_href, cta_label) = match self.license {
            Some(ConvertingLicense {
                server_connected: false,
                ..
            }) => {
                content = content.paragraph(
                    "No server has connected with your license key yet. The setup in Scanopy Cloud gives you one command that installs the server with your key, and shows when it connects.",
                );
                (links::SERVER_SETUP, "Set up your server")
            }
            Some(ConvertingLicense { air_gapped, .. }) => {
                content = content.paragraph(if air_gapped {
                    "Your air-gapped key covers the trial. After your first payment, download a new key from Settings > License in Scanopy Cloud and load it on your server."
                } else {
                    "Your license key keeps working through the change. There is nothing to update on your server."
                });
                (links::SETTINGS_BILLING, "Manage your plan")
            }
            None => (links::SETTINGS_BILLING, "Manage your plan"),
        };

        Body::new()
            .content(content)
            .cta(cta_href, cta_label)
            .render()
    }
}
