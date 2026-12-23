use super::{Body, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::email::dispatch::LimitResource;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent when an organization crosses 80% of a plan limit (hosts/sites/seats).
pub struct PlanLimitApproaching<'a> {
    pub first_name: Option<&'a str>,
    pub resource: LimitResource,
    pub current_count: u64,
    pub limit: u64,
    pub plan: BillingPlan,
    pub has_overage: bool,
}

impl Email for PlanLimitApproaching<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::PlanLimitApproaching)
    }

    fn subject(&self) -> String {
        format!("You're Approaching Your {} Limit", self.resource.as_str())
    }

    fn preview(&self) -> String {
        format!(
            "{} of {} {} used on {}.",
            self.current_count,
            self.limit,
            self.resource.as_str(),
            self.plan.name()
        )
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
        "plan_limit_approaching"
    }

    fn body_html(&self) -> String {
        let (limit_message, cta_href, cta_label) = if self.has_overage {
            (
                format!(
                    "Additional {} beyond your included amount will be billed automatically.",
                    self.resource.as_str()
                ),
                links::SETTINGS_BILLING,
                "View Billing",
            )
        } else {
            (
                "Upgrade your plan to increase your limits and keep growing.".to_string(),
                links::PLAN_PICKER,
                "Upgrade Plan",
            )
        };
        Body::new()
            .content(
                Content::new()
                    .heading("Approaching Plan Limit")
                    .paragraph(&format!("Hi {},", self.first_name.unwrap_or("there")))
                    .paragraph(&format!(
                        "You're using <strong>{}</strong> of your <strong>{}</strong> included {} on the {} plan.",
                        self.current_count, self.limit, self.resource.as_str(), self.plan.name()
                    ))
                    .paragraph(&limit_message),
            )
            .cta(cta_href, cta_label)
            .render()
    }
}
