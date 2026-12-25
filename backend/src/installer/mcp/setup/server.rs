//! `scanopy_setup_server`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use rmcp::schemars::{self, JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use strum::IntoEnumIterator;
use uuid::Uuid;

use super::daemon::target_os;
use super::{key_file, save_until_seen};
use crate::installer::mcp::connection::Server;
use crate::installer::report::SetupTarget;
use crate::server::billing::plans::get_purchasable_plans;
use crate::server::billing::types::base::BillingPlan;
use crate::server::daemons::r#impl::base::DaemonOs;
use crate::server::license::install_artifacts::{
    DATABASE_PASSWORD_PLACEHOLDER, ExternalDatabase, InstallMethod, LICENSE_KEY_PLACEHOLDER,
    SMTP_PASSWORD_PLACEHOLDER, ServerInstallCommand, ServerInstallSettings, ServerOs,
};
use crate::server::license::types::LicenseKeyType;
use crate::server::mcp::tool_routes::ToolRoute;
use crate::server::servers::r#impl::setup_change::{
    AgreedServerSetup, ServerSetupChange, ServerSetupPreviewRequest,
};
use crate::server::shared::types::metadata::HasId;

/// How long a plan change takes to reach the organization, at most.
const PLAN_WAIT_SECONDS: u32 = 30;

fn method_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({ "type": "string", "enum": InstallMethod::iter().collect::<Vec<_>>() })
}

fn os_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({ "type": "string", "enum": ServerOs::iter().collect::<Vec<_>>() })
}

fn plan_schema(_: &mut SchemaGenerator) -> Schema {
    let ids: BTreeSet<&str> = get_purchasable_plans()
        .iter()
        .filter(|plan| plan.license_plan().is_some())
        .map(|plan| plan.id())
        .collect();
    schemars::json_schema!({ "type": "string", "enum": ids })
}

fn yes() -> bool {
    true
}

/// A PostgreSQL database the user already runs.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseArgs {
    /// Host name or IPv4 address.
    pub host: String,
    /// Defaults to 5432.
    #[serde(default)]
    pub port: Option<u16>,
    pub name: String,
    pub username: String,
}

/// The mail server Scanopy sends email through.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EmailArgs {
    pub smtp_relay: String,
    /// Defaults to 465.
    #[serde(default)]
    pub smtp_port: Option<u16>,
    #[serde(default)]
    pub smtp_username: Option<String>,
    /// The address emails come from.
    pub from: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetupServerArgs {
    /// compose runs the server in Docker Compose, on Linux. binary installs a system service, and
    /// PostgreSQL with it.
    #[schemars(schema_with = "method_schema")]
    pub method: InstallMethod,
    /// The address users and daemons reach the server at, such as http://10.0.4.12:60072. Invites
    /// and most daemon installs need it.
    #[serde(default)]
    pub public_url: Option<String>,
    /// Users reach the server over HTTPS, through a reverse proxy.
    #[serde(default)]
    pub https: bool,
    /// The server's operating system. Defaults to linux.
    #[serde(default)]
    #[schemars(schema_with = "os_schema")]
    pub os: ServerOs,
    /// Install on this machine over SSH, as host or user@host. Leave it out to install on the
    /// machine you run on.
    #[serde(default)]
    pub ssh_host: Option<String>,
    /// The server's name in Scanopy.
    #[serde(default)]
    pub name: Option<String>,
    /// Also run a daemon on the server's host, which scans its network. Defaults to true.
    #[serde(default = "yes")]
    pub integrated_daemon: bool,
    /// The server has no internet access. It is set up from a folder downloaded elsewhere.
    #[serde(default)]
    pub air_gapped: bool,
    /// The server is for staging, testing or recovery.
    #[serde(default)]
    pub non_production: bool,
    #[serde(default)]
    pub existing_database: Option<DatabaseArgs>,
    #[serde(default)]
    pub email: Option<EmailArgs>,
    /// The self-hosted plan the user picked. Leave it out to keep their self-hosted plan, or to get
    /// the cheapest one that fits.
    #[serde(default)]
    #[schemars(schema_with = "plan_schema")]
    pub plan: Option<String>,
    /// Only invited people can sign up on the server. Defaults to true.
    #[serde(default = "yes")]
    pub invite_only: bool,
    /// The address shown to people the server turns away at sign-up.
    #[serde(default)]
    pub contact_email: Option<String>,
    /// Days to keep topology snapshots. Leave it out for what the plan includes.
    #[serde(default)]
    pub snapshot_retention_days: Option<u32>,
    /// The server doesn't ask GitHub for new releases.
    #[serde(default)]
    pub skip_release_checks: bool,
    /// Daemon install commands download from GitHub instead of get.scanopy.net.
    #[serde(default)]
    pub daemons_from_github: bool,
}

/// Where a setup got to.
pub enum Progress {
    /// The answer for the agent, with the command to run.
    Ready(Value),
    /// Nothing goes on until the user agrees to this.
    NeedsAgreement(ServerSetupChange),
}

impl SetupServerArgs {
    fn settings(&self) -> ServerInstallSettings {
        let email = self.email.as_ref();
        ServerInstallSettings {
            public_url: self.public_url.clone(),
            use_secure_session_cookies: self.https,
            smtp_relay: email.map(|e| e.smtp_relay.clone()),
            smtp_port: email.and_then(|e| e.smtp_port),
            smtp_username: email.and_then(|e| e.smtp_username.clone()),
            smtp_email: email.map(|e| e.from.clone()),
            air_gapped: self.air_gapped,
            integrated_daemon: self.integrated_daemon,
            non_production: self.non_production,
            external_database: self.existing_database.as_ref().map(|db| ExternalDatabase {
                host: db.host.clone(),
                port: db.port,
                name: db.name.clone(),
                username: db.username.clone(),
            }),
            os: self.os,
            method: Some(self.method),
            disable_registration: self.invite_only,
            server_admin_contact_email: self.contact_email.clone(),
            snapshot_retention_days_override: self.snapshot_retention_days,
            disable_update_check: self.skip_release_checks,
            disable_download_gateway: self.daemons_from_github,
            invites: Some(self.public_url.is_some()),
            daemon_poll: Some(self.public_url.is_some()),
            disable_install_reports: false,
        }
    }

    fn key_type(&self) -> LicenseKeyType {
        if self.air_gapped {
            LicenseKeyType::Offline
        } else {
            LicenseKeyType::Online
        }
    }
}

/// Sets the server up as far as the user has agreed. `agreed` names the change the user accepted.
pub async fn set_up(
    server: Arc<Server>,
    args: &SetupServerArgs,
    agreed: Option<String>,
) -> anyhow::Result<Progress> {
    // Everything that can be refused is, before anything changes.
    let settings = args.settings();
    settings.validate()?;
    let ssh_host = args.ssh_host.as_deref();
    if args.air_gapped {
        if ssh_host.is_some() {
            bail!("An air-gapped server is set up from a copied folder. Leave out ssh_host");
        }
    } else {
        let os = match args.os {
            ServerOs::Linux => DaemonOs::Linux,
            ServerOs::Windows => DaemonOs::Windows,
        };
        target_os(Some(os), ssh_host)?;
    }

    let request = ServerSetupPreviewRequest {
        key_type: args.key_type(),
        non_production: args.non_production,
        plan: args.plan.clone(),
    };
    let agreed = AgreedServerSetup {
        setup: request,
        change: agreed,
    };
    if let Some(change) = preview(&server, &agreed.setup).await? {
        if !agreed.covers(&change) {
            return Ok(Progress::NeedsAgreement(change));
        }
        if let Some(plan) = change.plan
            && let Some(change) = move_to(&server, plan, &agreed).await?
            && !agreed.covers(&change)
        {
            return Ok(Progress::NeedsAgreement(change));
        }
    }

    install(server, args, agreed).await.map(Progress::Ready)
}

async fn preview(
    server: &Server,
    request: &ServerSetupPreviewRequest,
) -> anyhow::Result<Option<ServerSetupChange>> {
    let body = serde_json::to_value(request)?;
    server
        .api(ToolRoute::PreviewServerSetup, None, &[], Some(&body))
        .await
}

/// Moves the organization to `plan`, and waits until it is there: the license key issued next is
/// for the plan the organization has. Returns what the setup still changes there.
async fn move_to(
    server: &Server,
    plan: BillingPlan,
    agreed: &AgreedServerSetup,
) -> anyhow::Result<Option<ServerSetupChange>> {
    let _: Value = server
        .api(
            ToolRoute::ChoosePlan,
            None,
            &[],
            Some(&json!({ "plan": plan, "agreed": agreed })),
        )
        .await?;
    for _ in 0..PLAN_WAIT_SECONDS {
        // The preview can refuse while the change is half recorded.
        if let Ok(change) = preview(server, &agreed.setup).await
            && change.as_ref().is_none_or(|change| change.plan.is_none())
        {
            return Ok(change);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    bail!("The plan change is taking longer than usual. Call this again in a minute")
}

async fn install(
    server: Arc<Server>,
    args: &SetupServerArgs,
    agreed: AgreedServerSetup,
) -> anyhow::Result<Value> {
    let ssh_host = args.ssh_host.as_deref();
    let issued: Value = server
        .api(
            ToolRoute::CreateLicenseKey,
            None,
            &[],
            Some(&json!({ "key_type": args.key_type(), "agreed": agreed })),
        )
        .await?;
    let key = issued["key"]
        .as_str()
        .ok_or_else(|| anyhow!("The server issued no license key"))?;
    let mut setup = serde_json::to_value(args.settings())?;
    let mut artifacts: Value = server
        .api(ToolRoute::ServerInstallCommand, None, &[], Some(&setup))
        .await?;
    setup["name"] = json!(args.name);
    setup["agreed"] = json!(agreed);
    let saved: Value = server
        .api(ToolRoute::SaveServerSetup, None, &[], Some(&setup))
        .await?;
    let id: Uuid = serde_json::from_value(saved["id"].clone())
        .context("The server's setup was saved without an id")?;

    // Passed on as it came: Scanopy Cloud can name a prerequisite this version doesn't know.
    let mut command = artifacts[json!(args.method).as_str().unwrap_or_default()].take();
    let needs_first = command["install_requires"].take();
    command["install_requires"] = json!([]);
    let command: ServerInstallCommand = serde_json::from_value(command)
        .context("Scanopy has no install command for this system")?;
    let file = if args.air_gapped {
        // It never contacts Scanopy, so only the hour ends the wait.
        key_file::save_until(key, || async { false })?
    } else {
        save_until_seen(server, SetupTarget::Server, id, key).await?
    };
    let with_key_file = |command: &str| {
        key_file::read_from_file(
            command,
            "--license-key",
            LICENSE_KEY_PLACEHOLDER,
            &file,
            ssh_host,
        )
    };
    let mut answer = json!({
        "server_id": id,
        "needs_first": needs_first,
        "needs": key_file::needs(ssh_host, false),
    });
    match &command.prepare {
        Some(download) => {
            answer["download_command"] = json!(with_key_file(download)?);
            answer["install_command"] = json!(command.install);
            answer["remove_download_command"] = json!(command.remove_download);
            answer["next"] = json!(
                "Run download_command on this machine, or on another with internet access and this key file. Copy the scanopy folder it makes to the server, and run install_command inside that folder there. Then run remove_download_command here, since the folder holds the license key. The server never contacts Scanopy, so check on the server that http://localhost:60072/api/health answers."
            );
        }
        None => {
            answer["command"] = json!(with_key_file(&command.install)?);
            answer["runs_on"] = json!(ssh_host.unwrap_or("this machine"));
            answer["next"] = json!(format!(
                "Run the command. Then call scanopy_get for server {id} until last_seen_at has a value: the server is running and its license works. {}",
                super::WHAT_ELSE
            ));
        }
    }
    if command.install.contains(SMTP_PASSWORD_PLACEHOLDER)
        || command.install.contains(DATABASE_PASSWORD_PLACEHOLDER)
    {
        answer["passwords"] = json!(format!(
            "The command still has {SMTP_PASSWORD_PLACEHOLDER} or {DATABASE_PASSWORD_PLACEHOLDER} in it. Don't ask for the password. Give the user the command to fill in and run."
        ));
    }
    Ok(answer)
}
