use super::compose::html_escape;
use super::{Body, Content, Email, EmailCategory, links};

/// Sent to every member of an organization on Scanopy Cloud that is due for deletion because
/// none of its members has signed in for 24 months: 30 days before, then 7 days before.
/// Signing in keeps the organization.
pub struct InactiveOrganizationNotice<'a> {
    pub organization_name: &'a str,
    /// The date the organization is deleted unless a member signs in.
    pub deletion_date: &'a str,
    /// The second notice, 7 days before; the first goes 30 days before.
    pub final_notice: bool,
}

impl Email for InactiveOrganizationNotice<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        format!(
            "Your Scanopy organization will be deleted on {}",
            self.deletion_date
        )
    }

    fn preview(&self) -> String {
        let ask = format!(
            "sign in before {} to keep {}.",
            self.deletion_date, self.organization_name
        );
        if self.final_notice {
            format!("Last notice: {ask}")
        } else {
            format!("Any member can {ask}")
        }
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Account
    }

    fn record(&self) -> Option<super::EmailRecord> {
        None
    }

    fn campaign(&self) -> &'static str {
        if self.final_notice {
            "inactive_org_notice_7"
        } else {
            "inactive_org_notice_30"
        }
    }

    fn body_html(&self) -> String {
        let content = Content::new()
            .heading("Sign in to keep your organization")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Nobody has signed in to your Scanopy organization <strong>{}</strong> for 24 months. On <strong>{}</strong> we delete the organization, every user account in it, and all of its data, including hosts, services, topology and scan history.",
                html_escape(self.organization_name),
                self.deletion_date
            ))
            .paragraph("To keep the organization, sign in once before then. Any member signing in keeps it.");

        Body::new()
            .content(content)
            .cta(links::APP_HOME, "Sign in to Scanopy")
            .render()
    }
}
