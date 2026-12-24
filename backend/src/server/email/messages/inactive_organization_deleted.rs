use super::compose::html_escape;
use super::{Body, Content, Email, EmailCategory, links};

/// Sent to each former member after Scanopy Cloud deleted an organization none of whose
/// members had signed in for 24 months, following [`super::InactiveOrganizationNotice`].
pub struct InactiveOrganizationDeleted<'a> {
    pub organization_name: &'a str,
}

impl Email for InactiveOrganizationDeleted<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        "Your Scanopy organization has been deleted".to_string()
    }

    fn preview(&self) -> String {
        format!(
            "Nobody signed in to {} for 24 months. Its data and accounts are gone.",
            self.organization_name
        )
    }

    fn category(&self) -> EmailCategory {
        EmailCategory::Account
    }

    fn record(&self) -> Option<super::EmailRecord> {
        None
    }

    fn campaign(&self) -> &'static str {
        "inactive_org_deleted"
    }

    fn body_html(&self) -> String {
        Body::new()
            .content(
                Content::new()
                    .heading("Organization deleted")
                    .paragraph("Hi there,")
                    .paragraph(&format!(
                        "Nobody had signed in to your Scanopy organization <strong>{}</strong> for 24 months, so we deleted it as our earlier emails said. Its data and every user account in it are gone.",
                        html_escape(self.organization_name)
                    ))
                    .paragraph("You can sign up again at any time."),
            )
            .cta(links::APP_HOME, "Create a new account")
            .render()
    }
}
