use super::{Body, Content, Email, EmailCategory, links, trial_extension_offer};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::service::format_timestamp;
use crate::server::shared::types::metadata::TypeMetadataProvider;
use chrono::{DateTime, Utc};

/// Sent instead of the cloud trial-ending email when the trial is for a
/// self-hosted plan. The cloud email recaps hosts, sites, daemons and
/// services found during the trial, and those all live on the customer's own
/// server, so the cloud org's counts are zero. What ends with this trial is
/// the license key, so the copy is about the key. A trial that converts gets `TrialConverting`
/// instead.
pub struct SelfHostedTrialEnding {
    pub plan: BillingPlan,
    /// When the key stops working and the server turns read-only if the trial lapses,
    /// which is after the trial's end. Paying keeps the key working only before the trial ends.
    /// The email names no day without it.
    pub key_stops_at: Option<DateTime<Utc>>,
    /// The org has not used its one self-serve extension, so the email offers it.
    pub can_extend: bool,
    /// A server has checked in with the org's key, or the key is air-gapped and can't. When no
    /// server has, the email points to the install in place of what happens to the server.
    pub server_connected: bool,
    /// The org runs an air-gapped key, which covers the trial and no more: after the first
    /// payment the server needs a new key, downloaded from Scanopy Cloud.
    pub air_gapped: bool,
    /// A quote is out that the org hasn't accepted. With no payment method, accepting it is the
    /// way to pay, so the email asks for that instead of a card.
    pub quote_pending: bool,
}

impl Email for SelfHostedTrialEnding {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Your Scanopy license trial ends in 3 days".to_string()
    }

    fn preview(&self) -> String {
        if !self.server_connected {
            "No server has connected with your key yet.".to_string()
        } else if self.quote_pending {
            "Accept your quote before the trial ends to keep your key working.".to_string()
        } else {
            "Add a payment method before the trial ends to keep your key working.".to_string()
        }
    }

    fn category(&self) -> EmailCategory {
        // Without a payment method the key stops working when the trial ends,
        // which takes the customer's server read-only.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts::plan(
            self.plan,
        )))
    }

    fn campaign(&self) -> &'static str {
        if self.quote_pending {
            "self_hosted_trial_ending_quote"
        } else {
            "self_hosted_trial_ending_no_payment"
        }
    }

    fn body_html(&self) -> String {
        let content = Content::new()
            .heading("Your license trial ends soon")
            .paragraph("Hi there,");

        let read_only = |key: &str, what_happens: &str| {
            self.key_stops_at.map_or_else(String::new, |day| {
                format!(
                    " {key} keeps working until {}, then your server {what_happens}.",
                    format_timestamp(day)
                )
            })
        };

        let (content, cta_href, cta_label) = if !self.server_connected {
            let opening = if self.quote_pending {
                format!(
                    "Your {} {} trial ends in 3 days, and your quote hasn't been accepted yet.",
                    self.plan.name(),
                    self.plan.billing_period()
                )
            } else {
                format!(
                    "Your {} {} trial ends in 3 days, and there is no payment method on file.",
                    self.plan.name(),
                    self.plan.billing_period()
                )
            };
            (
                content
                    .paragraph(&opening)
                    .paragraph(
                        "No server has connected with your license key yet. The setup in Scanopy Cloud gives you one command that installs the server with your key, and shows when it connects.",
                    ),
                links::SERVER_SETUP,
                "Set up your server",
            )
        } else if self.quote_pending {
            (
                content
                    .paragraph(&format!(
                        "Your {} {} trial ends in 3 days, and your quote hasn't been accepted yet.",
                        self.plan.name(), self.plan.billing_period()
                    ))
                    .paragraph(&format!(
                        "When the trial ends your license lapses.{} Accept the quote in Settings > Billing before the trial ends, and Scanopy sends the invoice for your purchase order.",
                        read_only("Your key", "goes read-only")
                    )),
                links::SETTINGS_BILLING,
                "Accept your quote",
            )
        } else {
            (
                content
                    .paragraph(&format!(
                        "Your {} {} trial ends in 3 days, and there is no payment method on file.",
                        self.plan.name(), self.plan.billing_period()
                    ))
                    .paragraph(&if self.air_gapped {
                        format!(
                            "When the trial ends your license lapses.{} Add a payment method in Settings before the trial ends. After your first payment, download a new key from Settings > License and load it on your server.",
                            read_only("Your air-gapped key", "goes read-only")
                        )
                    } else {
                        format!(
                            "When the trial ends your license lapses.{} Add a payment method in Settings before the trial ends to keep the same key working.",
                            read_only("Your key", "stops accepting it and goes read-only")
                        )
                    }),
                links::ADD_PAYMENT_METHOD,
                "Add payment method",
            )
        };
        let content = if self.can_extend {
            content.paragraph(&trial_extension_offer())
        } else {
            content
        };

        Body::new()
            .content(content)
            .cta(cta_href, cta_label)
            .render()
    }
}
