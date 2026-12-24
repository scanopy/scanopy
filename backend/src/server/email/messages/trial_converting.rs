use super::{Body, ComingCharge, Content, Email, EmailCategory, links, trial_extension_offer};
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent 7 days before a trial with a way to pay ends: names the first charge and its date, so the
/// owner can change or cancel the plan before it. A trial with no way to pay gets `TrialEnding` or
/// `SelfHostedTrialEnding` instead.
#[derive(Clone)]
pub struct TrialConverting {
    /// Taken when the trial ends and the subscription starts.
    pub charge: ComingCharge,
    /// The org has not used its one self-serve extension, so the email offers it.
    pub can_extend: bool,
    /// Set for a self-hosted plan.
    pub license: Option<ConvertingLicense>,
}

/// The license key of a self-hosted trial that converts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConvertingLicense {
    /// No server has checked in with the org's online key, so the email points to the install.
    NoServerYet,
    /// A server runs on the org's online key.
    Online,
    /// The key covers the trial and no more: after the first payment the server needs a new key,
    /// downloaded from Scanopy Cloud.
    AirGapped,
}

impl Email for TrialConverting {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::TrialConverting)
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy {} plan starts on {}",
            self.charge.plan.name(),
            self.charge.date()
        )
    }

    fn preview(&self) -> String {
        let charge = self.charge.notice();
        format!("{charge} Change or cancel your plan in Settings before then.")
    }

    fn category(&self) -> EmailCategory {
        // A first charge with no warning is what this email exists to prevent.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(self.charge.facts()))
    }

    fn campaign(&self) -> &'static str {
        if self.license.is_some() {
            "self_hosted_trial_ending_has_payment"
        } else {
            "trial_ending_has_payment"
        }
    }

    fn body_html(&self) -> String {
        let date = self.charge.date();
        let mut content = Content::new()
            .heading("Your trial ends soon")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Your trial ends on <strong>{date}</strong>. Your {} subscription starts then.",
                self.charge.plan.name(),
            ))
            .paragraph(&self.charge.explained());
        content = content.paragraph(&format!(
            "To change plans or cancel, open Billing in Settings before {date}. If you cancel, you aren't charged."
        ));
        if self.can_extend {
            content = content.paragraph(&trial_extension_offer());
        }

        let (cta_href, cta_label) = if self.license == Some(ConvertingLicense::NoServerYet) {
            (links::SERVER_SETUP, "Set up your server")
        } else {
            (links::SETTINGS_BILLING, "Manage your plan")
        };
        if let Some(license) = self.license {
            content = content.paragraph(match license {
                ConvertingLicense::NoServerYet => {
                    "No server has connected with your license key yet. The setup in Scanopy Cloud gives you one command that installs the server with your key, and shows when it connects."
                }
                ConvertingLicense::Online => {
                    "Your license key keeps working through the change. There is nothing to update on your server."
                }
                ConvertingLicense::AirGapped => {
                    "Your air-gapped key covers the trial. After your first payment, download a new key from Settings > License in Scanopy Cloud and load it on your server."
                }
            });
        }

        Body::new()
            .content(content)
            .cta(cta_href, cta_label)
            .render()
    }
}
