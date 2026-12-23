use super::{Body, Content, Email, EmailCategory, links};
use crate::server::billing::types::base::BillingPlan;
use crate::server::license::types::LicenseKeyType;
use crate::server::shared::types::metadata::TypeMetadataProvider;

/// Sent when an organization's plan changes: confirms the new plan and that the
/// change is effective immediately.
pub struct PlanChanged {
    pub plan: BillingPlan,
    /// The type of key the organization held when it moved off a self-hosted
    /// plan, which ends its license. `None` when it was not on one.
    pub ended_license: Option<LicenseKeyType>,
}

impl Email for PlanChanged {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Your Plan Has Changed".to_string()
    }

    fn preview(&self) -> String {
        match self.ended_license {
            None => format!("{} takes effect now.", self.plan.name()),
            Some(_) => format!(
                "{} takes effect now, and your self-hosted license has ended.",
                self.plan.name()
            ),
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(super::BillingFacts {
            plan: Some(self.plan),
            ..Default::default()
        }))
    }

    fn campaign(&self) -> &'static str {
        "plan_changed"
    }

    fn body_html(&self) -> String {
        let mut content = Content::new()
            .heading("Plan Updated")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Your Scanopy plan has been changed to {}. The change takes effect immediately.",
                self.plan.name()
            ));

        // An online key is refused at its next check-in. An air-gapped key
        // never checks in, so it runs to the expiry it was minted with.
        match self.ended_license {
            Some(LicenseKeyType::Online) => {
                content = content.paragraph(
                    "Your self-hosted license ended with this change. Your own server stops accepting its license key at the next check-in, within a few hours, and goes read-only.",
                );
            }
            Some(LicenseKeyType::Offline) => {
                content = content.paragraph(
                    "Your self-hosted license ended with this change. Your air-gapped key keeps working until the expiry date it carries, and then your server goes read-only.",
                );
            }
            None => {}
        }

        Body::new()
            .content(content)
            .cta(links::APP_HOME, "Open Scanopy")
            .render()
    }
}
