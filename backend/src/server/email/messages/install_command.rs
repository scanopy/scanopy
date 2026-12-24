use super::{
    Body, Content, Email, EmailCategory, InlineImage,
    compose::{CALLOUT_ICON, html_escape},
    links,
};
use crate::server::license::install_artifacts::{
    HostCheck, InstallMethod, InstallRequirement, SMTP_PASSWORD_PLACEHOLDER, ServerOs,
};
use crate::server::shared::types::metadata::TypeMetadataProvider;

const SERVER_INSTALL_DOCS_URL: &str =
    "https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial";
const DAEMON_INSTALL_DOCS_URL: &str = "https://scanopy.net/docs/setting-up-daemons/";

/// What an install command installs.
#[derive(Debug, Clone, Copy)]
pub enum InstallTarget {
    /// A daemon.
    Daemon,
    /// A self-hosted server, by the chosen method on the chosen OS.
    Server { method: InstallMethod, os: ServerOs },
}

/// The steps the setup shows, in its order, with the key and placeholders filled in. Built from
/// the same install artifacts the modal renders, so the email and the modal list the same steps.
#[derive(Debug, Clone, Default)]
pub struct InstallSteps<'a> {
    /// What the host running `install` needs first.
    pub install_requires: &'a [InstallRequirement],
    /// Run on the server before the download, to check it matches the setup's architecture.
    pub arch_check: Option<&'a HostCheck>,
    /// Run on the server before the download, to check it runs the setup's OS release.
    pub os_check: Option<&'a HostCheck>,
    /// Run on a machine with internet access. Its folder is then copied to the host.
    pub download: Option<String>,
    /// Deletes the downloaded folder from the download machine, when the folder holds a key.
    pub remove_download: Option<String>,
    /// Run on the host.
    pub install: String,
}

/// Delivers the install steps the recipient asked for.
pub struct InstallCommand<'a> {
    pub steps: InstallSteps<'a>,
    pub target: InstallTarget,
}

impl InstallCommand<'_> {
    /// Where the install runs, as the steps name it.
    fn host(&self) -> String {
        match self.target {
            InstallTarget::Daemon => "the daemon's host".to_string(),
            // The setup modal calls it the server whatever the method, so the email does too.
            InstallTarget::Server { os, .. } => match os {
                ServerOs::Linux => "the server".to_string(),
                ServerOs::Windows => {
                    "the server, in PowerShell opened with Run as administrator".to_string()
                }
            },
        }
    }

    /// The folder the download fills, which the copy step names.
    fn folder(&self) -> &'static str {
        match self.target {
            InstallTarget::Daemon => "daemon-bundle",
            InstallTarget::Server { .. } => "scanopy",
        }
    }
}

/// The "Before you start" items, in the modal's order (`InstallPrerequisites.svelte`): the
/// architecture check, the OS release check, then each requirement. Each is a label and its detail
/// as HTML.
fn before_you_start(steps: &InstallSteps<'_>, machine: &str) -> Vec<(String, String)> {
    let check = |label: &str, check: &HostCheck, what: &str| {
        (
            label.to_string(),
            format!(
                "On the server, run <code>{}</code>. It should print <code>{}</code>. If it prints something else, pick that {what} in the Scanopy setup before you download.",
                html_escape(&check.command),
                html_escape(&check.expected)
            ),
        )
    };
    let requirement = |r: &InstallRequirement| {
        let docs = r.prerequisite.metadata()["docs_url"]
            .as_str()
            .map(|url| {
                format!(
                    r#" <a href="{}">Docker's install guide</a>"#,
                    html_escape(url)
                )
            })
            .unwrap_or_default();
        (
            format!("Install {} on {machine}", r.prerequisite.name()),
            format!(
                "{} {}{docs}",
                html_escape(r.purpose.description()),
                html_escape(r.prerequisite.description())
            ),
        )
    };
    steps
        .arch_check
        .map(|c| check("Check the server's architecture", c, "architecture"))
        .into_iter()
        .chain(
            steps
                .os_check
                .map(|c| check("Check the server's OS release", c, "OS")),
        )
        .chain(steps.install_requires.iter().map(requirement))
        .collect()
}

impl Email for InstallCommand<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        match self.target {
            InstallTarget::Daemon => "Your daemon install steps".to_string(),
            InstallTarget::Server { .. } => "Your Scanopy server install steps".to_string(),
        }
    }

    fn preview(&self) -> String {
        match (&self.steps.download, self.target) {
            (Some(_), InstallTarget::Daemon) => {
                "Download on a machine with internet access, then install on the daemon's host."
                    .to_string()
            }
            (Some(_), InstallTarget::Server { .. }) => {
                "Download on a machine with internet access, then install on the server."
                    .to_string()
            }
            (None, InstallTarget::Daemon) => {
                "Run it on the daemon's host to install the daemon.".to_string()
            }
            (None, InstallTarget::Server { .. }) => {
                "The command installs the server with your license key in it.".to_string()
            }
        }
    }

    fn category(&self) -> EmailCategory {
        match self.target {
            InstallTarget::Daemon => EmailCategory::DaemonSetup,
            // Carries the license key, like the other license emails.
            InstallTarget::Server { .. } => EmailCategory::Billing,
        }
    }

    fn record(&self) -> Option<super::EmailRecord> {
        None
    }

    fn campaign(&self) -> &'static str {
        match self.target {
            InstallTarget::Daemon => "install_command",
            InstallTarget::Server { .. } => "server_install_command",
        }
    }

    fn body_inline_images(&self) -> Vec<InlineImage> {
        if before_you_start(&self.steps, &self.host()).is_empty() {
            return Vec::new();
        }
        InlineImage::glyph(CALLOUT_ICON).into_iter().collect()
    }

    fn body_html(&self) -> String {
        let host = self.host();
        let mut content = Content::new()
            .heading("Install Steps")
            .paragraph("Hi there,")
            .paragraph(match self.target {
                InstallTarget::Daemon => {
                    "Here are the daemon install steps you requested."
                }
                InstallTarget::Server { .. } => {
                    "Here are the Scanopy server install steps you requested, with your license key in them. The install generates the database password on the host, so no password is in this email."
                }
            });

        let before = before_you_start(&self.steps, &host);
        if !before.is_empty() {
            content = content.checklist("Before you start", &before);
        }

        let folder = self.folder();
        content = match &self.steps.download {
            Some(download) => {
                content = content
                    .subheading("Step 1: Download")
                    .paragraph(&format!(
                        "On a machine with internet access, run this. It downloads what the install needs into a {folder} folder:"
                    ))
                    .code(download)
                    .subheading("Step 2: Copy the folder")
                    .paragraph(&format!("Copy the {folder} folder to {host}."));
                if let Some(remove) = &self.steps.remove_download {
                    content = content
                        .paragraph("Once it's copied, delete the folder from the download machine. It holds your license key:")
                        .code(remove);
                }
                content
                    .subheading("Step 3: Install")
                    .paragraph(&format!(
                        "On {host}, open a shell in the {folder} folder and run:"
                    ))
                    .code(&self.steps.install)
            }
            None => content
                .paragraph(&format!("Run this on {host}:"))
                .code(&self.steps.install),
        };

        if self.steps.install.contains(SMTP_PASSWORD_PLACEHOLDER) {
            content = content.paragraph(&format!(
                "Replace {} with your SMTP password before you run it.",
                html_escape(SMTP_PASSWORD_PLACEHOLDER)
            ));
        }
        let (docs, guide) = match self.target {
            InstallTarget::Daemon => (DAEMON_INSTALL_DOCS_URL, "daemon setup guide"),
            InstallTarget::Server { .. } => (SERVER_INSTALL_DOCS_URL, "commercial edition guide"),
        };
        content = content.paragraph(&format!(
            r#"The <a href="{}">{guide}</a> covers each step and what to check if the install doesn't connect."#,
            self.with_utm(docs)
        ));
        Body::new()
            .content(content)
            .cta(links::APP_HOME, "Open Scanopy")
            .render()
    }
}
