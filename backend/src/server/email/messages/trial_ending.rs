use super::{
    BILLING_DETAILS_TAGLINE, Body, Content, Email, EmailCategory, links, trial_extension_offer,
};
use crate::server::billing::types::base::BillingPlan;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent 3 days before a cloud trial with no way to pay ends: recaps trial value and prompts the
/// user to add a payment method. A trial that converts gets `TrialConverting` instead.
pub struct TrialEnding {
    pub plan: BillingPlan,
    pub hosts_count: u64,
    pub sites_count: u64,
    pub daemons_count: u64,
    pub services_count: u64,
    pub days_into_trial: i64,
    /// The org has not used its one self-serve extension, so the email offers it.
    pub can_extend: bool,
}

impl Email for TrialEnding {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Your Trial Ends in 3 Days".to_string()
    }

    fn preview(&self) -> String {
        format!(
            "Add a payment method to keep {}. Without one you move to Free.",
            self.plan.name()
        )
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::TrialAndUsage
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts {
            plan: Some(self.plan),
            ..Default::default()
        }))
    }

    fn campaign(&self) -> &'static str {
        "trial_ending_no_payment"
    }

    fn body_html(&self) -> String {
        let main = Content::new()
                .heading("Your Trial Ends Soon")
                .paragraph("Hi there,")
                .paragraph(&format!(
                    "Your {} {} trial ends in 3 days. To keep all your features and data, add a payment method before the trial expires.",
                    self.plan.name(), self.plan.billing_period()
                ))
                .paragraph("If no payment method is added, your organization moves to Free when the trial ends.")
                .paragraph(BILLING_DETAILS_TAGLINE);
        let main = if self.can_extend {
            main.paragraph(&trial_extension_offer())
        } else {
            main
        };

        let recap_table = format!(
            r#"                            <table cellpadding="0" cellspacing="0" border="0" width="100%" style="border-collapse: collapse;">
                                <tr>
                                    <td style="padding: 8px 0; font-size: 14px; color: #4a4a4a;"><strong>{hosts}</strong> hosts discovered</td>
                                    <td style="padding: 8px 0; font-size: 14px; color: #4a4a4a;"><strong>{sites}</strong> sites mapped</td>
                                </tr>
                                <tr>
                                    <td style="padding: 8px 0; font-size: 14px; color: #4a4a4a;"><strong>{daemons}</strong> daemons connected</td>
                                    <td style="padding: 8px 0; font-size: 14px; color: #4a4a4a;"><strong>{services}</strong> services identified</td>
                                </tr>
                                <tr>
                                    <td colspan="2" style="padding: 8px 0; font-size: 14px; color: #4a4a4a;"><strong>{days}</strong> days into your trial</td>
                                </tr>
                            </table>
"#,
            hosts = self.hosts_count,
            sites = self.sites_count,
            daemons = self.daemons_count,
            services = self.services_count,
            days = self.days_into_trial,
        );

        Body::new()
            .content(main)
            .content_named(
                "Trial Recap",
                Content::new()
                    .subheading("Here's what Scanopy found during your trial")
                    .raw(&recap_table),
            )
            .cta(links::ADD_PAYMENT_METHOD, "Add Payment Method")
            .render()
    }
}
