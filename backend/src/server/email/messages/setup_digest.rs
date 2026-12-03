use super::{
    Body, Content, Email, EmailCategory, components::render_card, compose::html_escape, links,
};

const COMMERCIAL_DOCS_URL: &str =
    "https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial";

/// One open Setup step as the Setup digest lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupLine {
    /// The step's name, as its Setup row reads.
    pub name: &'static str,
    /// What the step does.
    pub description: &'static str,
    /// Where the step's fix happens in the app: [`links::setup_item`] of its `fix_path`.
    pub link: String,
}

/// The weekly reminder of the org's open Setup steps, sent to its owner.
pub struct SetupDigest<'a> {
    /// Never empty: with no step open the digest isn't due.
    pub steps: &'a [SetupLine],
    /// The org holds a self-hosted license on Scanopy Cloud, so its one step is installing its
    /// server. The email is about the license key, like the other license emails.
    pub license_server: bool,
}

impl Email for SetupDigest<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::SetupDigest)
    }

    fn subject(&self) -> String {
        match self.steps {
            _ if self.license_server => "Your Scanopy server hasn't connected yet".to_string(),
            [one] => format!("Next step in Scanopy: {}", one.name),
            many => format!("{} Setup steps are still open in Scanopy", many.len()),
        }
    }

    /// The license key's server goes under Billing, since an org locked out of the cloud app by
    /// its license gets no Product onboarding email there.
    fn category(&self) -> EmailCategory {
        if self.license_server {
            EmailCategory::Billing
        } else {
            EmailCategory::ProductOnboarding
        }
    }

    fn campaign(&self) -> &'static str {
        "setup_digest"
    }

    fn body_html(&self) -> String {
        let cards: String = self
            .steps
            .iter()
            .map(|step| {
                let header = format!(
                    r#"<div style="font-size: 16px; font-weight: 600; color: #1a1a1a;">{}</div>"#,
                    html_escape(step.name)
                );
                let body = format!(
                    r#"<p style="margin: 0 0 10px 0; font-size: 14px; line-height: 20px; color: #4a4a4a;">{}</p><a href="{}" style="color: #2563eb; font-size: 14px; font-weight: 600; text-decoration: none;">Open in Scanopy &rarr;</a>"#,
                    html_escape(step.description),
                    step.link,
                );
                render_card(&header, &body)
            })
            .collect();
        let intro = match self.steps {
            [_] => "This Setup step is still open:",
            _ => "These Setup steps are still open:",
        };
        let mut content = Content::new()
            .heading("Finish setting up Scanopy")
            .paragraph("Hi there,")
            .paragraph(intro)
            .raw(&cards);
        if self.license_server {
            content = content.paragraph(&format!(
                r#"If you already installed a server, check that <strong>SCANOPY_LICENSE_KEY</strong> is set on it. A server started without the key runs as the free Community Edition and never connects. The <a href="{}">commercial edition guide</a> covers what to check."#,
                self.with_utm(COMMERCIAL_DOCS_URL)
            ));
        }
        let (cta_href, cta_label) = if self.license_server {
            (links::SERVER_SETUP, "Set up your server")
        } else {
            (links::APP_SETUP, "Open Setup")
        };
        Body::new()
            .content(content)
            .cta(cta_href, cta_label)
            .render()
    }
}
