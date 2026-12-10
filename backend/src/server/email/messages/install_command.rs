use super::{Body, Content, Email, EmailCategory, compose::html_escape, links};
use crate::server::license::install_artifacts::{
    SMTP_PASSWORD_PLACEHOLDER, ServerInstallMethod, ServerOs,
};

const SERVER_INSTALL_DOCS_URL: &str =
    "https://scanopy.net/docs/self-hosted-server/installation/?edition=commercial";

/// What an install command installs.
#[derive(Debug, Clone, Copy)]
pub enum InstallTarget<'a> {
    /// A daemon, on the named OS.
    Daemon { os: &'a str },
    /// A self-hosted server, by the chosen method on the chosen OS. An air-gapped install has a
    /// download step, `prepare`, to run on a machine with internet access first.
    Server {
        method: ServerInstallMethod,
        os: ServerOs,
        prepare: Option<&'a str>,
    },
}

/// Delivers a ready-to-run install command the recipient asked for.
pub struct InstallCommand<'a> {
    pub install_command: &'a str,
    pub target: InstallTarget<'a>,
}

impl Email for InstallCommand<'_> {
    fn delivery(&self) -> super::Delivery {
        super::Delivery::Immediate
    }

    fn subject(&self) -> String {
        match self.target {
            InstallTarget::Daemon { .. } => "Your Daemon Install Command".to_string(),
            InstallTarget::Server { .. } => "Your Scanopy server install command".to_string(),
        }
    }

    fn preview(&self) -> String {
        match self.target {
            InstallTarget::Daemon { os } => {
                format!("Run it on your {os} machine to install the daemon.")
            }
            InstallTarget::Server { prepare: None, .. } => {
                "The command installs the server with your license key in it.".to_string()
            }
            InstallTarget::Server {
                prepare: Some(_), ..
            } => "Download on a machine with internet access, then install on your server."
                .to_string(),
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
        let content = Content::new()
            .heading("Install Command")
            .paragraph("Hi there,");
        let content = match self.target {
            InstallTarget::Daemon { os } => content
                .paragraph(&format!(
                    "Here's the daemon install command you requested. Run it on your {os} machine to set up your Scanopy daemon."
                ))
                .code(self.install_command)
                .raw(
                    r#"                            <p style="margin: 0 0 10px 0; font-size: 14px; line-height: 20px; color: #6b7280;">Copy and paste this command into your terminal. The daemon will download, install, and start automatically.</p>
"#,
                ),
            InstallTarget::Server {
                method,
                os,
                prepare,
            } => {
                let host = match (method, os) {
                    (ServerInstallMethod::Compose, _) => "the Docker host",
                    (ServerInstallMethod::Binary, ServerOs::Linux) => "your Debian or Ubuntu host",
                    (ServerInstallMethod::Binary, ServerOs::Windows) => {
                        "your Windows server, in PowerShell opened with Run as administrator"
                    }
                };
                let mut content = content.paragraph(
                    "Here's the Scanopy server install command you requested, with your license key in it. It generates the database password on the host, so no password is in this email.",
                );
                content = match prepare {
                    Some(prepare) => content
                        .paragraph("First, on a machine with internet access, run this. It downloads everything the server needs into a scanopy directory:")
                        .code(prepare)
                        .paragraph(&format!(
                            "Copy that directory to {host}, then run this inside it:"
                        ))
                        .code(self.install_command),
                    None => content
                        .paragraph(&format!("Run it on {host}:"))
                        .code(self.install_command),
                };
                if self.install_command.contains(SMTP_PASSWORD_PLACEHOLDER) {
                    content = content.paragraph(&format!(
                        "Replace {} with your SMTP password before you run it.",
                        html_escape(SMTP_PASSWORD_PLACEHOLDER)
                    ));
                }
                content.paragraph(&format!(
                    r#"The <a href="{}">commercial edition guide</a> covers each step and what to check if the server doesn't connect."#,
                    self.with_utm(SERVER_INSTALL_DOCS_URL)
                ))
            }
        };
        Body::new()
            .content(content)
            .cta(links::APP_HOME, "Open Scanopy")
            .render()
    }
}
