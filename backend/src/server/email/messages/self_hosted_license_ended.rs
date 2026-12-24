use super::{Body, Content, Email, EmailCategory, KeyEnd, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::service::format_timestamp;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent instead of the cloud cancelled / trial-expired emails when the
/// subscription that ended was for a self-hosted plan. Those emails describe
/// a read-only cloud account. This customer's hosts are on their own server,
/// and what they lose is the license key.
pub struct SelfHostedLicenseEnded {
    pub plan: BillingPlan,
    /// The subscription ended because a trial ran out with no payment method,
    /// as opposed to a paid subscription being cancelled.
    pub was_trial: bool,
    /// An online key keeps working until `key_end`, because the org keeps
    /// its plan and the cloud keeps serving its entitlement until then.
    /// An air-gapped key carries its expiry inside it and runs until then.
    pub air_gapped: bool,
    /// The online key's end. The email names no day without it. Unused when
    /// `defaulted`: nothing was paid for, so there is no date to run to.
    pub key_end: Option<KeyEnd>,
    /// The invoice went unpaid and was written off, so the licence stopped
    /// with it. An air-gapped key is unaffected either way — one is only ever
    /// minted against a period already settled, so the key the customer holds
    /// was paid for and runs to its own expiry regardless.
    pub defaulted: bool,
    /// A server has checked in with the org's key, or the key is air-gapped and can't. With no
    /// server there is nothing to go read-only, so the email skips what happens to one.
    pub server_connected: bool,
}

impl Email for SelfHostedLicenseEnded {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        if self.was_trial {
            "Your Scanopy license trial has ended".to_string()
        } else if self.defaulted {
            "Your Scanopy license has stopped".to_string()
        } else {
            "Your Scanopy license has ended".to_string()
        }
    }

    fn preview(&self) -> String {
        if !self.server_connected {
            if self.defaulted {
                "Your invoice went unpaid past its due date.".to_string()
            } else if self.was_trial {
                "No payment method was on file when the trial ended.".to_string()
            } else {
                "Your subscription was cancelled, and the license ended with it.".to_string()
            }
        } else if self.defaulted {
            "Your invoice went unpaid, so your server goes read-only at its next check-in."
                .to_string()
        } else if self.air_gapped {
            "Your air-gapped key works until the expiry date it carries.".to_string()
        } else {
            match self.key_end {
                Some(KeyEnd::StoppedOn(day)) => format!(
                    "Your key stopped working on {}, so your server is read-only.",
                    format_timestamp(day)
                ),
                Some(KeyEnd::WorksUntil(day)) if self.was_trial => format!(
                    "No payment method was on file. Your key works until {}.",
                    format_timestamp(day)
                ),
                Some(KeyEnd::WorksUntil(day)) => format!(
                    "Your key works until {}, then your server goes read-only.",
                    format_timestamp(day)
                ),
                None => "Your server goes read-only once your key stops working.".to_string(),
            }
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts::plan(
            self.plan,
        )))
    }

    fn campaign(&self) -> &'static str {
        "self_hosted_license_ended"
    }

    fn body_html(&self) -> String {
        let (heading, opening) = if self.was_trial {
            (
                "Your license trial has ended",
                format!(
                    "Your {} trial ended without a payment method on file, so the license was not renewed.",
                    self.plan.name()
                ),
            )
        } else if self.defaulted {
            (
                "Your license has stopped",
                format!(
                    "Your invoice for {} went unpaid past its due date, so we have written it off and the license stopped with it.",
                    self.plan.name()
                ),
            )
        } else {
            (
                "Your license has ended",
                format!(
                    "Your {} subscription has been cancelled, and the license ended with it.",
                    self.plan.name()
                ),
            )
        };

        let mut content = Content::new()
            .heading(heading)
            .paragraph("Hi there,")
            .paragraph(&opening);

        content = if !self.server_connected {
            content
        } else if self.air_gapped {
            content.paragraph(
                "You are using an air-gapped key. It keeps working until the expiry date it was issued with, and after that your server stops accepting it and goes read-only.",
            )
        } else if self.defaulted {
            content.paragraph(
                "Your license key has stopped, so your server is read-only from its next check-in. Your data stays on your server.",
            )
        } else {
            content.paragraph(&match self.key_end {
                Some(KeyEnd::StoppedOn(day)) => format!(
                    "Your license key stopped working on {}, so your server is read-only. Your data stays on your server.",
                    format_timestamp(day)
                ),
                Some(KeyEnd::WorksUntil(day)) => format!(
                    "Your license key keeps working until {}. After that your server stops accepting it and goes read-only. Your data stays on your server.",
                    format_timestamp(day)
                ),
                None => "Once your license key stops working, your server goes read-only. Your data stays on your server.".to_string(),
            })
        };

        content = if self.defaulted {
            content.paragraph(&format!(
                "Pay the invoice from Settings to start your {} plan and license again, or contact billing@scanopy.net if this is wrong.",
                self.plan.name()
            ))
        } else {
            let renewing = if matches!(self.key_end, Some(KeyEnd::StoppedOn(_))) && !self.air_gapped
            {
                "make the same key work again"
            } else {
                "keep the same key working"
            };
            content.paragraph(&format!(
                "Your Scanopy Cloud account stays on {}. Renew from Settings to {renewing}, or choose another self-hosted plan.",
                self.plan.name()
            ))
        };

        Body::new()
            .content(content)
            .cta(
                links::SETTINGS_BILLING,
                if self.defaulted {
                    "Pay invoice"
                } else {
                    "Renew license"
                },
            )
            .render()
    }
}
