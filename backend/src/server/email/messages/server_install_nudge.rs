use super::{Body, Content, Email, EmailCategory, links};

const COMMERCIAL_DOCS_URL: &str =
    "https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial";

/// Sent once per online key that no server has checked in with
/// `LICENSE_SERVER_MISSING_AFTER_HOURS` after it was issued. A server started
/// without the key runs as the Community Edition and never checks in, so the
/// email also says how to tell.
pub struct ServerInstallNudge<'a> {
    pub plan_name: &'a str,
}

impl Email for ServerInstallNudge<'_> {
    fn subject(&self) -> String {
        "Your Scanopy server hasn't connected yet".to_string()
    }

    fn category(&self) -> EmailCategory {
        // About the license key, like the other license emails.
        EmailCategory::Billing
    }

    fn campaign(&self) -> &'static str {
        "self_hosted_server_install_nudge"
    }

    fn body_html(&self) -> String {
        let content = Content::new()
            .heading("Set up your Scanopy server")
            .paragraph("Hi there,")
            .paragraph(&format!(
                "Your {} license key is ready, and no server has checked in with it yet.",
                self.plan_name
            ))
            .paragraph(
                "The server setup in Scanopy Cloud gives you one command that installs the server with your key, and shows when the server connects.",
            )
            .paragraph(&format!(
                r#"If you already installed a server, check that <strong>SCANOPY_LICENSE_KEY</strong> is set on it. A server started without the key runs as the free Community Edition and never connects. The <a href="{}">commercial edition guide</a> covers what to check."#,
                self.with_utm(COMMERCIAL_DOCS_URL)
            ));

        Body::new()
            .content(content)
            .cta(links::SERVER_SETUP, "Set up your server")
            .render()
    }
}
