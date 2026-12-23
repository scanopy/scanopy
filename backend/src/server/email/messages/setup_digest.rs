use super::{
    Body, Content, Email, EmailCategory, InlineImage, components::render_card,
    compose::html_escape, links, tiled_header,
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
    /// The label of the button on the step's Setup row, which the link reads.
    pub action: &'static str,
    /// Where the step's fix happens in the app: [`links::setup_item`] of its `fix_path`.
    pub link: String,
    /// The step's row icon tile. `None` for a pair with no rendered tile.
    pub tile: Option<InlineImage>,
}

/// The weekly reminder of the org's open Setup steps, sent to its owner.
pub struct SetupDigest<'a> {
    /// Never empty: with no step open the digest isn't due.
    pub steps: &'a [SetupLine],
    /// The Open steps on the owner's Setup list, the same count the app's Setup badge shows.
    /// Locked and Done steps don't count.
    pub steps_left: usize,
    /// The org holds a self-hosted license on Scanopy Cloud, so its one step is installing its
    /// server. The email is about the license key, like the other license emails.
    pub license_server: bool,
}

impl Email for SetupDigest<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Scheduled(super::ScheduledEmail::SetupDigest)
    }

    fn subject(&self) -> String {
        match self.steps_left {
            _ if self.license_server => "Your Scanopy server hasn't connected yet".to_string(),
            1 => "1 Setup step left in Scanopy".to_string(),
            n => format!("{n} Setup steps left in Scanopy"),
        }
    }

    /// The license key's server goes under Billing, since an org locked out of the cloud app by
    /// its license gets no Product onboarding email there.
    fn preview(&self) -> String {
        if self.license_server {
            return "Run the setup command from Scanopy Cloud to connect your server.".to_string();
        }
        match self.steps.first() {
            Some(step) => format!("Next step: {}", step.name),
            None => "Open Setup in Scanopy to see what's left.".to_string(),
        }
    }

    fn category(&self) -> EmailCategory {
        if self.license_server {
            EmailCategory::Billing
        } else {
            EmailCategory::ProductOnboarding
        }
    }

    fn record(&self) -> Option<super::EmailRecord> {
        None
    }

    fn campaign(&self) -> &'static str {
        "setup_digest"
    }

    fn body_inline_images(&self) -> Vec<InlineImage> {
        InlineImage::distinct(self.steps.iter().filter_map(|step| step.tile.as_ref()))
    }

    fn body_html(&self) -> String {
        let cards: String = self
            .steps
            .iter()
            .map(|step| {
                let title = format!(
                    r#"<div style="font-size: 16px; font-weight: 600; color: #1a1a1a;">{}</div>"#,
                    html_escape(step.name)
                );
                let header = tiled_header(step.tile.as_ref(), &title);
                let body = format!(
                    r#"<p style="margin: 0 0 10px 0; font-size: 14px; line-height: 20px; color: #4a4a4a;">{}</p><a href="{}" style="color: #2563eb; font-size: 14px; font-weight: 600; text-decoration: none;">{} &rarr;</a>"#,
                    html_escape(step.description),
                    step.link,
                    html_escape(step.action),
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
        // The subject counts every Open step, as the app's Setup badge does; the cards list only
        // the next ones. Name the rest, so the email accounts for the subject's count.
        match self.steps_left.saturating_sub(self.steps.len()) {
            0 => {}
            1 => content = content.paragraph("1 more step is open in Setup."),
            more => content = content.paragraph(&format!("{more} more steps are open in Setup.")),
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn step(name: &'static str) -> SetupLine {
        SetupLine {
            name,
            description: "What the step does.",
            action: name,
            link: links::app_path("#setup"),
            tile: None,
        }
    }

    /// The subject counts every Open step and the cards list only the next ones, so the body names
    /// how many more are open: an email titled "3 Setup steps left" with one card says 2 more.
    #[test]
    fn the_body_accounts_for_the_steps_the_subject_counts() {
        let steps = [step("Install a daemon")];
        let digest = |steps_left| SetupDigest {
            steps: &steps,
            steps_left,
            license_server: false,
        };

        assert_eq!(digest(3).subject(), "3 Setup steps left in Scanopy");
        assert!(
            digest(3)
                .body_html()
                .contains("2 more steps are open in Setup.")
        );
        assert!(
            digest(2)
                .body_html()
                .contains("1 more step is open in Setup.")
        );
        assert!(!digest(1).body_html().contains("more step"));
    }
}
