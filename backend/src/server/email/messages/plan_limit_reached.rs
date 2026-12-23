use super::{Body, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::dispatch::LimitResource;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent when an organization hits a plan limit (hosts/sites/seats).
pub struct PlanLimitReached<'a> {
    pub first_name: Option<&'a str>,
    pub resource: LimitResource,
    pub current_count: u64,
    pub limit: u64,
    pub plan: BillingPlan,
    pub has_overage: bool,
}

impl Email for PlanLimitReached<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::PlanLimitReached)
    }

    fn subject(&self) -> String {
        format!("You've Reached Your {} Limit", self.resource.as_str())
    }

    fn preview(&self) -> String {
        if self.has_overage {
            format!(
                "Extra {} beyond {} are billed automatically.",
                self.resource.as_str(),
                self.limit
            )
        } else {
            format!("Upgrade to add more {}.", self.resource.as_str())
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::TrialAndUsage
    }

    fn record(&self) -> Option<super::EmailRecord> {
        self.has_overage.then(|| {
            super::EmailRecord::Billing(super::BillingFacts {
                plan: Some(self.plan),
                ..Default::default()
            })
        })
    }

    fn campaign(&self) -> &'static str {
        "plan_limit_reached"
    }

    fn body_html(&self) -> String {
        let (limit_message, cta_href, cta_label) = if self.has_overage {
            (
                format!(
                    "Additional {} beyond your included amount are being billed automatically.",
                    self.resource.as_str()
                ),
                links::SETTINGS_BILLING,
                "View Billing",
            )
        } else {
            (
                format!(
                    "You won't be able to add new {} until you upgrade.",
                    self.resource.as_str()
                ),
                links::PLAN_PICKER,
                "Upgrade Plan",
            )
        };
        Body::new()
            .content(
                Content::new()
                    .heading("Plan Limit Reached")
                    .paragraph(&format!("Hi {},", self.first_name.unwrap_or("there")))
                    .paragraph(&format!(
                        "You've reached <strong>{}</strong> of your <strong>{}</strong> included {} on the {} plan.",
                        self.current_count, self.limit, self.resource.as_str(), self.plan.name()
                    ))
                    .paragraph(&limit_message),
            )
            .cta(cta_href, cta_label)
            .render()
    }
}
