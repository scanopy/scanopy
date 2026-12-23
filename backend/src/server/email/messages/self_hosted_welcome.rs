use chrono::{DateTime, Utc};

use super::{Body, Content, Email, EmailCategory, links, price_and_renewal};
use crate::server::{
    billing::types::base::BillingPlan, email::service::format_timestamp,
    shared::types::metadata::TypeMetadataProvider,
};

const COMMERCIAL_DOCS_URL: &str =
    "https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial";
const BOOK_DEMO_URL: &str = "https://cal.com/mferrandiz/scanopy-demo";

/// Sent when an organization moves onto a self-hosted plan, before it has a
/// server: points to the server setup, whose install command carries the
/// license key, and (on plans that include an onboarding call) to booking time
/// with the team.
pub struct SelfHostedWelcome {
    pub plan: BillingPlan,
    pub start: LicenseStart,
}

/// How an organization came onto its self-hosted plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LicenseStart {
    Trial {
        days: u32,
    },
    /// Switched from a cloud plan during its trial, which goes on.
    TrialContinues {
        ends_at: Option<DateTime<Utc>>,
    },
    /// Bought outright, or switched to from a paid cloud plan.
    Paid {
        renews_at: Option<DateTime<Utc>>,
    },
}

impl Email for SelfHostedWelcome {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        format!("Your Scanopy {} license", self.plan.name())
    }

    fn preview(&self) -> String {
        match self.start {
            LicenseStart::Trial { days } => {
                format!("Your {days}-day trial has started. Set up your server with one command.")
            }
            LicenseStart::TrialContinues { .. } | LicenseStart::Paid { .. } => {
                "Set up your server from Scanopy Cloud with one command.".to_string()
            }
        }
    }

    fn category(&self) -> EmailCategory {
        // Points to the server setup: without it the customer cannot run the
        // software they just signed up for.
        EmailCategory::Billing
    }

    fn record(&self) -> Option<super::EmailRecord> {
        Some(super::EmailRecord::Billing(match self.start {
            LicenseStart::Trial { .. } | LicenseStart::TrialContinues { .. } => {
                super::BillingFacts::plan(self.plan)
            }
            LicenseStart::Paid { renews_at } => {
                super::BillingFacts::plan_charge(&self.plan, renews_at)
            }
        }))
    }

    fn campaign(&self) -> &'static str {
        "self_hosted_welcome"
    }

    fn body_html(&self) -> String {
        let mut content = Content::new()
            .heading(&format!("Welcome to Scanopy {}", self.plan.name()))
            .paragraph("Hi there,")
            .paragraph(
                "Your license is ready. Set up your server from Scanopy Cloud: pick the features you want, and the setup gives you one command that installs the server with your license key and shows when it connects.",
            );

        content = match self.start {
            LicenseStart::Trial { days } => content.paragraph(&format!(
                "Your {days}-day trial has started, and no card is required during it. Add a payment method before it ends to keep your license key working.",
            )),
            LicenseStart::TrialContinues { ends_at } => {
                let until = ends_at.map_or_else(String::new, |at| {
                    format!(" until {}", format_timestamp(at))
                });
                content.paragraph(&format!(
                    "Your trial continues{until}. To keep your license key working after it, add a payment method in Settings > Billing if you haven't yet."
                ))
            }
            LicenseStart::Paid { renews_at } => {
                let content = content.paragraph(
                "Your subscription is active. Your license key keeps working for as long as the subscription is paid.",
                );
                match price_and_renewal(&self.plan, renews_at) {
                    Some(price) => content.paragraph(&price),
                    None => content,
                }
            }
        };

        if self.plan.features().onboarding_call {
            content = content.paragraph(&format!(
                r#"Your plan includes an onboarding call. <a href="{}">Book time with us</a> and we will help you get it running."#,
                self.with_utm(BOOK_DEMO_URL)
            ));
        }

        content = content.paragraph(&format!(
            r#"To install with your own tooling, follow the <a href="{}">installation guide</a>."#,
            self.with_utm(COMMERCIAL_DOCS_URL)
        ));

        Body::new()
            .content(content)
            .cta(links::SERVER_SETUP, "Set up your server")
            .render()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::billing::plans::{get_self_hosted_plus_plan, get_self_hosted_standard_plan};

    fn rendered_link(html: &str, prefix: &str) -> url::Url {
        html.split("href=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .find(|href| href.starts_with(prefix))
            .and_then(|href| url::Url::parse(&href.replace("&amp;", "&")).ok())
            .unwrap_or_else(|| panic!("no parseable link to {prefix}"))
    }

    fn query(url: &url::Url, key: &str) -> Option<String> {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    }

    #[test]
    fn the_button_opens_the_server_setup() {
        let email = SelfHostedWelcome {
            plan: get_self_hosted_standard_plan(),
            start: LicenseStart::Trial { days: 14 },
        };
        let html = email.render_html("https://app.example.test", false);

        let setup = rendered_link(&html, "https://app.example.test/");
        assert_eq!(query(&setup, "modal").as_deref(), Some("server-setup"));
        assert!(!html.contains("SCANOPY_LICENSE_KEY"));
    }

    #[test]
    fn the_install_link_opens_the_commercial_edition_with_its_utm_params() {
        let email = SelfHostedWelcome {
            plan: get_self_hosted_plus_plan(),
            start: LicenseStart::Trial { days: 30 },
        };
        let html = email.render_html("https://app.example.test", false);

        let docs = rendered_link(&html, "https://scanopy.net/docs/");
        assert_eq!(query(&docs, "edition").as_deref(), Some("commercial"));
        assert_eq!(
            query(&docs, "utm_campaign").as_deref(),
            Some("self_hosted_welcome")
        );

        let demo = rendered_link(&html, BOOK_DEMO_URL);
        assert_eq!(query(&demo, "utm_source").as_deref(), Some("email"));
    }
}
