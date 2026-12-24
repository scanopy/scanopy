use super::{Body, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::service::format_timestamp;
use crate::server::shared::types::metadata::TypeMetadataProvider;
use chrono::{DateTime, Utc};

/// Sent instead of the cloud cancelled / trial-expired emails when the
/// subscription that ended was for a self-hosted plan. Those emails describe
/// a read-only cloud account. This customer's hosts are on their own server,
/// and what they lose is the license key.
pub struct SelfHostedLicenseEnded {
    pub plan: BillingPlan,
    /// The subscription ended because a trial ran out with no payment method,
    /// as opposed to a paid subscription being cancelled.
    pub was_trial: bool,
    /// An online key keeps working until `key_stops_at`, because the org keeps
    /// its plan and the cloud keeps serving its entitlement until then.
    /// An air-gapped key carries its expiry inside it and runs until then.
    pub air_gapped: bool,
    /// When the online key stops working and the server turns read-only. The
    /// email names no day without it. Unused when `defaulted`: nothing was
    /// paid for, so there is no date to run to.
    pub key_stops_at: Option<DateTime<Utc>>,
    /// When the email is sent. A card that keeps failing ends the subscription
    /// after the key stopped.
    pub now: DateTime<Utc>,
    /// The invoice went unpaid and was written off, so the licence stopped
    /// with it. An air-gapped key is unaffected either way — one is only ever
    /// minted against a period already settled, so the key the customer holds
    /// was paid for and runs to its own expiry regardless.
    pub defaulted: bool,
    /// A server has checked in with the org's key, or the key is air-gapped and can't. With no
    /// server there is nothing to go read-only, so the email skips what happens to one.
    pub server_connected: bool,
}

impl SelfHostedLicenseEnded {
    fn has_stopped(&self) -> bool {
        self.key_stops_at.is_some_and(|at| at <= self.now)
    }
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
        if self.defaulted {
            "Your invoice went unpaid, so your server goes read-only at its next check-in."
                .to_string()
        } else if self.air_gapped {
            "Your air-gapped key works until the expiry date it carries.".to_string()
        } else if self.was_trial && !self.server_connected {
            "No payment method was on file when the trial ended.".to_string()
        } else {
            match self.key_stops_at.map(format_timestamp) {
                Some(day) if self.has_stopped() => {
                    format!("Your key stopped working on {day}, so your server is read-only.")
                }
                Some(day) if self.was_trial => {
                    format!("No payment method was on file. Your key works until {day}.")
                }
                Some(day) => {
                    format!("Your key works until {day}, then your server goes read-only.")
                }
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
            content.paragraph(&match self.key_stops_at.map(format_timestamp) {
                Some(day) if self.has_stopped() => format!(
                    "Your license key stopped working on {day}, so your server is read-only. Your data stays on your server."
                ),
                Some(day) => format!(
                    "Your license key keeps working until {day}. After that your server stops accepting it and goes read-only. Your data stays on your server."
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
            let renewing = if self.has_stopped() && !self.air_gapped {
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
