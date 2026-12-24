//! The setup tools. They run on the user's machine, so a new daemon's or server's key goes into a
//! file here and never into the AI agent's chat. Each calls the REST API with the MCP key, which
//! the API holds to its owner's permission level and sites.

mod credential;
mod daemon;
mod dialog;
pub mod key_file;
mod server;
// Every test installs over SSH, which `key_file::check_ssh_host` refuses on Windows.
#[cfg(all(test, unix))]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use rmcp::{
    RoleServer,
    handler::server::{
        tool::{InputResponses, RequestState},
        wrapper::Parameters,
    },
    model::{CallToolResponse, CallToolResult, ContentBlock},
    schemars::{self, JsonSchema},
    service::RequestContext,
    tool, tool_router,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use self::dialog::{Answer, Dialog};
use self::server::Progress;
use super::connection::Server;
use super::proxy::Proxy;
use crate::server::mcp::setup_routes::SetupRoute;

pub const INSTRUCTIONS: &str = "\n\n\
Setting up daemons and servers:\n\
- Settle the choices in one message before the first setup call. Offer a default for each, leave \
out what the user already told you, and look up what you can.\n\
- For a daemon, ask which site it scans, when there are several, and which devices it should read \
with a credential, such as SNMP switches or a UniFi controller. Create those credentials before the \
daemon.\n\
- For a server, ask whether it goes on this machine or another, the address people will reach it \
at, Docker Compose or a system service, whether it is behind HTTPS, whether it sends email, whether \
it uses a database they already run, and whether a daemon should run beside it.\n\
- A setup tool returns a command. Run it, or give it to the user when it needs a password you \
can't type. Setup is finished when the daemon or server has connected, not when the tool returns.\n\
- The key is in a file the command reads. Never open that file or print its contents.\n\
- When the install stops, it prints the failure's name. Find it with scanopy_describe and \
install_failures, apply its fix, and run the command again.\n\
- When a server setup changes the plan, the trial or a license key, Scanopy asks the user itself. \
Never describe the price or agree for them. When the tool answers with a link instead, give them \
the link.";

/// The end of a setup's last step.
const WHAT_ELSE: &str = "Then tell the user in a sentence that you can now also answer questions about their network, such as what is on it and what depends on a device.";

#[derive(Deserialize, JsonSchema)]
pub struct CreateSiteArgs {
    /// The site's name, such as the office or building.
    pub name: String,
}

/// What a setup installs.
#[derive(Clone, Copy)]
enum Installed {
    Daemon,
    Server,
}

impl Installed {
    fn route(self) -> SetupRoute {
        match self {
            Self::Daemon => SetupRoute::Daemon,
            Self::Server => SetupRoute::Server,
        }
    }

    /// When it last contacted Scanopy. Read from the JSON, since a newer Scanopy can answer with a
    /// value elsewhere in the record that this version doesn't know.
    fn last_seen(self, record: &Value) -> Value {
        let field = match self {
            Self::Daemon => "last_seen",
            Self::Server => "last_seen_at",
        };
        record[field].clone()
    }
}

/// Saves `secret` in a key file that goes once the daemon or server contacts Scanopy again, or after
/// an hour.
async fn save_until_seen(
    server: Arc<Server>,
    installed: Installed,
    id: Uuid,
    secret: &str,
) -> anyhow::Result<PathBuf> {
    let route = installed.route();
    let before: Value = server.api(route, Some(id), &[], None).await?;
    let before = installed.last_seen(&before);
    key_file::save_until(secret, move || {
        let server = server.clone();
        let before = before.clone();
        async move {
            let record: anyhow::Result<Value> = server.api(route, Some(id), &[], None).await;
            let seen = record.map(|record| installed.last_seen(&record));
            seen.is_ok_and(|seen| !seen.is_null() && seen != before)
        }
    })
}

fn reply(result: anyhow::Result<Value>) -> CallToolResult {
    match result {
        Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
        Err(e) => CallToolResult::error(vec![ContentBlock::text(format!("{e:#}"))]),
    }
}

#[tool_router(router = setup_tools, vis = "pub(super)")]
impl Proxy {
    #[tool(
        name = "scanopy_create_site",
        description = "Creates a site: one network location, such as an office, that daemons scan. Needs an Admin key.",
        annotations(
            title = "Create a site",
            read_only_hint = false,
            destructive_hint = false
        )
    )]
    async fn create_site(&self, Parameters(args): Parameters<CreateSiteArgs>) -> CallToolResult {
        let created = async {
            let site: Value = self
                .server
                .api(
                    SetupRoute::CreateSite,
                    None,
                    &[],
                    Some(&json!({ "name": args.name })),
                )
                .await?;
            Ok(json!({ "id": site["id"], "name": site["name"] }))
        };
        reply(created.await)
    }

    #[tool(
        name = "scanopy_create_credential",
        description = "Creates a credential a daemon uses to read devices, such as SNMP or UniFi. A secret is the path of a file on the daemon's host that holds it: never ask the user for the secret itself. A daemon in Docker can't read those files. Call it with only credential_type to list that type's fields. Needs an Admin key.",
        annotations(
            title = "Create a credential",
            read_only_hint = false,
            destructive_hint = false
        )
    )]
    async fn create_credential(
        &self,
        Parameters(args): Parameters<credential::CreateCredentialArgs>,
    ) -> CallToolResult {
        reply(credential::create(&self.server, args).await)
    }

    #[tool(
        name = "scanopy_setup_daemon",
        description = "Creates a daemon, the program that scans a site's network, and returns the command that installs it. Run the command on the machine that will scan. Needs an Admin key.",
        annotations(
            title = "Set up a daemon",
            read_only_hint = false,
            destructive_hint = false
        )
    )]
    async fn setup_daemon(
        &self,
        Parameters(args): Parameters<daemon::SetupDaemonArgs>,
    ) -> CallToolResult {
        reply(daemon::set_up(self.server.clone(), args).await)
    }

    #[tool(
        name = "scanopy_setup_server",
        description = "Sets up a self-hosted Scanopy server and returns the command that installs it. Creates the license key when there is none. When that starts a trial, changes the plan or replaces the key, Scanopy asks the user first. Needs an Owner key from Scanopy Cloud.",
        annotations(
            title = "Set up a server",
            read_only_hint = false,
            destructive_hint = true
        )
    )]
    async fn setup_server(
        &self,
        Parameters(args): Parameters<server::SetupServerArgs>,
        RequestState(shown): RequestState,
        InputResponses(answers): InputResponses,
        context: RequestContext<RoleServer>,
    ) -> CallToolResponse {
        let mut dialog = Dialog::new(context, json!(args).to_string().into(), answers, shown);
        let mut agreed = dialog.accepted();
        loop {
            match server::set_up(self.server.clone(), &args, agreed).await {
                Ok(Progress::Ready(answer)) => return reply(Ok(answer)).into(),
                Ok(Progress::NeedsAgreement(change)) => match dialog.ask(&change).await {
                    Answer::Agreed => agreed = Some(change.name),
                    Answer::End(response) => return response,
                },
                Err(e) => return reply(Err(e)).into(),
            }
        }
    }
}
