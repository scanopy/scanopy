use super::{Body, Content, Email, EmailCategory, compose::html_escape, links};
use crate::server::license::install_artifacts::{
    HostCheck, InstallMethod, InstallRequirement, SMTP_PASSWORD_PLACEHOLDER, ServerOs,
};
use crate::server::shared::types::metadata::TypeMetadataProvider;

const SERVER_INSTALL_DOCS_URL: &str =
    "https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial";
const DAEMON_INSTALL_DOCS_URL: &str = "https://scanopy.net/docs/setting-up-daemons/";

/// What an install command installs.
#[derive(Debug, Clone, Copy)]
pub enum InstallTarget<'a> {
    /// A daemon, on the named OS.
    Daemon { os: &'a str },
    /// A self-hosted server, by the chosen method on the chosen OS.
    Server { method: InstallMethod, os: ServerOs },
}

/// The steps the setup shows, in its order, with the key and placeholders filled in. Built from
/// the same install artifacts the modal renders, so the email and the modal list the same steps.
#[derive(Debug, Clone, Default)]
pub struct InstallSteps<'a> {
    /// What the machine running `download` needs first.
    pub prepare_requires: &'a [InstallRequirement],
    /// What the host running `install` needs first.
    pub install_requires: &'a [InstallRequirement],
    /// Run on the server before the download, to check it matches the setup's architecture.
    pub arch_check: Option<&'a HostCheck>,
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
    pub target: InstallTarget<'a>,
}

impl InstallCommand<'_> {
    /// Where the install runs, as the steps name it.
    fn host(&self) -> String {
        match self.target {
            InstallTarget::Daemon { os } => format!("your {os} machine"),
            InstallTarget::Server { method, os } => match (method, os) {
                (InstallMethod::Compose, _) => "the Docker host".to_string(),
                (InstallMethod::Binary, ServerOs::Linux) => {
                    "your Debian or Ubuntu host".to_string()
                }
                (InstallMethod::Binary, ServerOs::Windows) => {
                    "your Windows server, in PowerShell opened with Run as administrator"
                        .to_string()
                }
            },
        }
    }

    /// The folder the download fills, which the copy step names.
    fn folder(&self) -> &'static str {
        match self.target {
            InstallTarget::Daemon { .. } => "daemon-bundle",
            InstallTarget::Server { .. } => "scanopy",
        }
    }
}

/// One "Before you start" line: where to install it, what it is for here, and what it is.
fn requirement_line(requirement: &InstallRequirement, machine: &str) -> String {
    format!(
        "Install {} on {machine}. {} {}",
        requirement.prerequisite.name(),
        requirement.purpose.description(),
        requirement.prerequisite.description()
    )
}

impl Email for InstallCommand<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        match self.target {
            InstallTarget::Daemon { .. } => "Your daemon install steps".to_string(),
            InstallTarget::Server { .. } => "Your Scanopy server install steps".to_string(),
        }
    }

    fn preview(&self) -> String {
        match (&self.steps.download, self.target) {
            (Some(_), _) => {
                "Download on a machine with internet access, then install on your host.".to_string()
            }
            (None, InstallTarget::Daemon { os }) => {
                format!("Run it on your {os} machine to install the daemon.")
            }
            (None, InstallTarget::Server { .. }) => {
                "The command installs the server with your license key in it.".to_string()
            }
        }
    }

    fn category(&self) -> EmailCategory {
        match self.target {
            InstallTarget::Daemon { .. } => EmailCategory::DaemonSetup,
            // Carries the license key, like the other license emails.
            InstallTarget::Server { .. } => EmailCategory::Billing,
        }
    }

    fn campaign(&self) -> &'static str {
        match self.target {
            InstallTarget::Daemon { .. } => "install_command",
            InstallTarget::Server { .. } => "server_install_command",
        }
    }

    fn body_html(&self) -> String {
        let host = self.host();
        let mut content = Content::new()
            .heading("Install Steps")
            .paragraph("Hi there,")
            .paragraph(match self.target {
                InstallTarget::Daemon { .. } => {
                    "Here are the daemon install steps you requested."
                }
                InstallTarget::Server { .. } => {
                    "Here are the Scanopy server install steps you requested, with your license key in them. The install generates the database password on the host, so no password is in this email."
                }
            });

        let requirements: Vec<String> = self
            .steps
            .prepare_requires
            .iter()
            .map(|r| requirement_line(r, "the machine that runs the download"))
            .chain(
                self.steps
                    .install_requires
                    .iter()
                    .map(|r| requirement_line(r, &host)),
            )
            .collect();
        if !requirements.is_empty() || self.steps.arch_check.is_some() {
            content = content.subheading("Before you start");
            if let Some(check) = self.steps.arch_check {
                content = content.paragraph(&format!(
                    "On the server, run <code>{}</code>. It should print <code>{}</code>. If it prints something else, pick that architecture in the Scanopy setup before you download.",
                    html_escape(&check.command),
                    html_escape(&check.expected)
                ));
            }
            for line in &requirements {
                content = content.paragraph(&html_escape(line));
            }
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
            InstallTarget::Daemon { .. } => (DAEMON_INSTALL_DOCS_URL, "daemon setup guide"),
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
