use super::{Body, Content, Email, EmailCategory, links, trial_extension_offer};

/// Sent instead of the cloud trial-ending email when the trial is for a
/// self-hosted plan. The cloud email recaps hosts, sites, daemons and
/// services found during the trial, and those all live on the customer's own
/// server, so the cloud org's counts are zero. What ends with this trial is
/// the license key, so the copy is about the key.
pub struct SelfHostedTrialEnding<'a> {
    pub plan_name: &'a str,
    pub billing_period: &'a str,
    pub has_payment: bool,
    /// Formatted date the key stops working if the trial lapses: the trial
    /// end plus the buffer every key is minted with. Used only when there is
    /// no payment method.
    pub key_expires: &'a str,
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

impl Email for SelfHostedTrialEnding<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Your Scanopy license trial ends in 3 days".to_string()
    }

    fn preview(&self) -> String {
        if !self.server_connected {
            "No server has connected with your key yet.".to_string()
        } else if self.has_payment {
            format!(
                "Your {} subscription starts then, billed to your payment method on file.",
                self.plan_name
            )
        } else if self.quote_pending {
            format!(
                "Accept your quote before {} to keep your key working.",
                self.key_expires
            )
        } else {
            format!(
                "Add a payment method before {} to keep your key working.",
                self.key_expires
            )
        }
    }

    fn category(&self) -> EmailCategory {
        // Without a payment method the key stops working when the trial ends,
        // which takes the customer's server read-only.
        EmailCategory::Billing
    }

    fn campaign(&self) -> &'static str {
        if self.has_payment {
            "self_hosted_trial_ending_has_payment"
        } else if self.quote_pending {
            "self_hosted_trial_ending_quote"
        } else {
            "self_hosted_trial_ending_no_payment"
        }
    }

    fn body_html(&self) -> String {
        let content = Content::new()
            .heading("Your license trial ends soon")
            .paragraph("Hi there,");

        let (content, cta_href, cta_label) = if !self.server_connected {
            let opening = if self.has_payment {
                format!(
                    "Your {0} {1} trial ends in 3 days, and your {0} {1} subscription starts then, billed to the payment method on file.",
                    self.plan_name, self.billing_period
                )
            } else if self.quote_pending {
                format!(
                    "Your {} {} trial ends in 3 days, and your quote hasn't been accepted yet.",
                    self.plan_name, self.billing_period
                )
            } else {
                format!(
                    "Your {} {} trial ends in 3 days, and there is no payment method on file.",
                    self.plan_name, self.billing_period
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
        } else if self.has_payment {
            (
                content
                    .paragraph(&format!(
                        "Your {0} {1} trial ends in 3 days. Your {0} {1} subscription starts then, billed to the payment method on file.",
                        self.plan_name, self.billing_period
                    ))
                    .paragraph(if self.air_gapped {
                        "Your air-gapped key covers the trial. After your first payment, download a new key from Settings > License in Scanopy Cloud and load it on your server."
                    } else {
                        "Your license key keeps working through the change. There is nothing to update on your server."
                    }),
                links::SETTINGS_BILLING,
                "View your license",
            )
        } else if self.quote_pending {
            (
                content
                    .paragraph(&format!(
                        "Your {} {} trial ends in 3 days, and your quote hasn't been accepted yet.",
                        self.plan_name, self.billing_period
                    ))
                    .paragraph(&format!(
                        "When the trial ends your license lapses. Your key keeps working until {}, then your server goes read-only. Accept the quote in Settings > Billing before then, and Scanopy sends the invoice for your purchase order.",
                        self.key_expires
                    )),
                links::SETTINGS_BILLING,
                "Accept your quote",
            )
        } else {
            (
                content
                    .paragraph(&format!(
                        "Your {} {} trial ends in 3 days, and there is no payment method on file.",
                        self.plan_name, self.billing_period
                    ))
                    .paragraph(&if self.air_gapped {
                        format!(
                            "When the trial ends your license lapses. Your air-gapped key keeps working until {}, then your server goes read-only. Add a payment method in Settings before then. After your first payment, download a new key from Settings > License and load it on your server.",
                            self.key_expires
                        )
                    } else {
                        format!(
                            "When the trial ends your license lapses. Your key keeps working until {}, then your server stops accepting it and goes read-only. Add a payment method in Settings before then to keep the same key working.",
                            self.key_expires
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
