use super::{Body, Content, Email, EmailCategory, links};

/// Sent when an organization hits a plan limit (hosts/sites/seats).
pub struct PlanLimitReached<'a> {
    pub first_name: Option<&'a str>,
    pub limit_type: &'a str,
    pub current_count: u64,
    pub limit: u64,
    pub plan_name: &'a str,
    pub has_overage: bool,
}

impl Email for PlanLimitReached<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::PlanLimitReached)
    }

    fn subject(&self) -> String {
        format!("You've Reached Your {} Limit", self.limit_type)
    }

    fn preview(&self) -> String {
        if self.has_overage {
            format!(
                "Extra {} beyond {} are billed automatically.",
                self.limit_type, self.limit
            )
        } else {
            format!("Upgrade to add more {}.", self.limit_type)
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::TrialAndUsage
    }

    fn campaign(&self) -> &'static str {
        "plan_limit_reached"
    }

    fn body_html(&self) -> String {
        let (limit_message, cta_href, cta_label) = if self.has_overage {
            (
                format!(
                    "Additional {} beyond your included amount are being billed automatically.",
                    self.limit_type
                ),
                links::SETTINGS_BILLING,
                "View Billing",
            )
        } else {
            (
                format!(
                    "You won't be able to add new {} until you upgrade.",
                    self.limit_type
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
                        self.current_count, self.limit, self.limit_type, self.plan_name
                    ))
                    .paragraph(&limit_message),
            )
            .cta(cta_href, cta_label)
            .render()
    }
}
