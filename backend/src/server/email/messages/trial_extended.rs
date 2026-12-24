use chrono::{DateTime, Utc};

use super::{BILLING_DETAILS_TAGLINE, Body, ComingCharge, Content, Email, EmailCategory, links};
use crate::server::{
    billing::types::base::BillingPlan,
    email::service::format_timestamp,
    shared::{events::types::TrialExtensionSource, types::metadata::TypeMetadataProvider},
};

/// What happens when the extended trial ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtendedTrialEnd {
    /// The subscription starts, charged to the payment method on file, or billed by a sent
    /// invoice.
    Converts { bills_by_invoice: bool },
    /// Nothing can pay for the subscription, so the trial ends without it.
    NoPaymentMethod,
    /// A cancellation is scheduled, so the trial ends without a charge.
    CancellationScheduled,
}

/// Sent when a trial's end moves later, by the org's own extension or by
/// Scanopy staff. States the new end date and what happens on it, worded as
/// `TrialEnding` and `SelfHostedTrialEnding` word it. The subscriber sends
/// none for a `PlanSwitch`, which the wording below treats as staff.
pub struct TrialExtended {
    pub source: TrialExtensionSource,
    pub plan: BillingPlan,
    pub days_added: u32,
    pub new_trial_end: DateTime<Utc>,
    pub end: ExtendedTrialEnd,
    /// For a self-hosted plan, when the key stops working and the server turns read-only if the
    /// license lapses. The email names no day without it.
    pub key_stops_at: Option<DateTime<Utc>>,
}

impl TrialExtended {
    fn licensed(&self) -> bool {
        self.plan.license_plan().is_some()
    }

    /// The first charge, which `TrialConverting` names exactly 7 days before it.
    fn charge(&self, bills_by_invoice: bool) -> ComingCharge {
        ComingCharge {
            plan: self.plan,
            bills_by_invoice,
            expected_at: self.new_trial_end,
            upcoming: None,
        }
    }
}

impl Email for TrialExtended {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        match self.source {
            TrialExtensionSource::User => format!(
                "Your trial now ends on {}",
                format_timestamp(self.new_trial_end)
            ),
            TrialExtensionSource::Staff | TrialExtensionSource::PlanSwitch => {
                format!(
                    "We've extended your trial to {}",
                    format_timestamp(self.new_trial_end)
                )
            }
        }
    }

    fn preview(&self) -> String {
        match (self.end, self.licensed()) {
            (ExtendedTrialEnd::Converts { bills_by_invoice }, _) => {
                self.charge(bills_by_invoice).notice()
            }
            (ExtendedTrialEnd::NoPaymentMethod, false) => format!(
                "Add a payment method before then to keep {}.",
                self.plan.name()
            ),
            (ExtendedTrialEnd::NoPaymentMethod, true) => {
                "Add a payment method before then to keep your license key working.".to_string()
            }
            (ExtendedTrialEnd::CancellationScheduled, false) => {
                "Your subscription is set to cancel, so you move to Free then.".to_string()
            }
            (ExtendedTrialEnd::CancellationScheduled, true) => {
                "Your subscription is set to cancel, so your license lapses then.".to_string()
            }
        }
    }

    fn category(&self) -> EmailCategory {
        // It moves the date a card is charged or a license lapses, and it
        // goes to self-hosted plans too.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(match self.end {
            ExtendedTrialEnd::Converts { bills_by_invoice } => {
                self.charge(bills_by_invoice).facts()
            }
            ExtendedTrialEnd::NoPaymentMethod | ExtendedTrialEnd::CancellationScheduled => {
                super::BillingFacts::plan(self.plan)
            }
        }))
    }

    fn campaign(&self) -> &'static str {
        match self.source {
            TrialExtensionSource::User => "trial_extended_user",
            TrialExtensionSource::Staff | TrialExtensionSource::PlanSwitch => {
                "trial_extended_staff"
            }
        }
    }

    fn body_html(&self) -> String {
        let days = if self.days_added == 1 {
            "1 day".to_string()
        } else {
            format!("{} days", self.days_added)
        };
        let (heading, who) = match self.source {
            TrialExtensionSource::User => ("Your trial is extended", "You"),
            TrialExtensionSource::Staff | TrialExtensionSource::PlanSwitch => {
                ("We've extended your trial", "We")
            }
        };

        let content = Content::new()
            .heading(heading)
            .paragraph("Hi there,")
            .paragraph(&format!(
                "{who} added {days} to your {} {} trial. It now ends on {}.",
                self.plan.name(),
                self.plan.billing_period(),
                format_timestamp(self.new_trial_end)
            ));

        let read_only = self.key_stops_at.map_or_else(String::new, |day| {
            format!(
                " Your key keeps working until {}, then your server stops accepting it and goes read-only.",
                format_timestamp(day)
            )
        });
        let content = match (self.end, self.licensed()) {
            (ExtendedTrialEnd::Converts { bills_by_invoice }, licensed) => {
                let content = content.paragraph(&format!(
                    "When the trial ends, your {} subscription starts. {}",
                    self.plan.name(),
                    self.charge(bills_by_invoice).notice()
                ));
                if licensed {
                    content.paragraph(
                        "Your license key keeps working through the change. There is nothing to update on your server.",
                    )
                } else {
                    content
                }
            }
            (ExtendedTrialEnd::NoPaymentMethod, false) => content.paragraph(
                "There is no payment method on file. Add one before the trial ends to keep your plan. Without one, your organization moves to Free when the trial ends.",
            ),
            (ExtendedTrialEnd::NoPaymentMethod, true) => content.paragraph(&format!(
                "There is no payment method on file, so your license lapses when the trial ends.{read_only} Add a payment method before the trial ends to keep the same key working."
            )),
            (ExtendedTrialEnd::CancellationScheduled, false) => content.paragraph(
                "Your subscription is set to cancel, so your organization moves to Free when the trial ends.",
            ),
            (ExtendedTrialEnd::CancellationScheduled, true) => {
                content.paragraph(&format!(
                    "Your subscription is set to cancel, so your license lapses when the trial ends.{read_only}"
                ))
            }
        };

        // As in `TrialEnding` and `SelfHostedTrialEnding`: a license plan's key
        // goes with the license CTA.
        let (content, cta_href, cta_label) = match (self.end, self.licensed()) {
            (ExtendedTrialEnd::NoPaymentMethod, true) => {
                (content, links::ADD_PAYMENT_METHOD, "Add payment method")
            }
            (ExtendedTrialEnd::NoPaymentMethod, false) => (
                content.paragraph(BILLING_DETAILS_TAGLINE),
                links::ADD_PAYMENT_METHOD,
                "Add Payment Method",
            ),
            (_, true) => (content, links::SETTINGS_BILLING, "View your license"),
            (_, false) => (
                content.paragraph(BILLING_DETAILS_TAGLINE),
                links::SETTINGS_BILLING,
                "View Billing",
            ),
        };

        Body::new()
            .content(content)
            .cta(cta_href, cta_label)
            .render()
    }
}
