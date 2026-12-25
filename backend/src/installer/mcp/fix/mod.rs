//! `scanopy_fix_issues`: lists the open Issues with what clears them, changes what an agent can
//! change in Scanopy, and runs each scan once its Issues are handled.
//!
//! The server says who fixes an Issue, which checks find its cause and which scans clear it. This
//! passes that on as it came, so a type or action newer than this version reaches the agent too.

mod change;
mod scans;
#[cfg(all(test, unix))]
mod tests;

use anyhow::{Context, anyhow, bail};
use rmcp::{
    handler::server::wrapper::Parameters,
    model::CallToolResult,
    schemars::{self, JsonSchema, Schema, SchemaGenerator},
    tool, tool_router,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub use self::scans::Fixes;
use super::connection::Server;
use super::proxy::Proxy;
use super::setup::reply;
use crate::server::mcp::tools::ids_schema;

pub const INSTRUCTIONS: &str = "\n\n\
Fixing Issues:\n\
- Start with scanopy_fix_issues and no arguments. Tell the user in one message what you will \
change, then fix every Issue you can before you report.\n\
- fixed_by says who makes the fix. agent_in_scanopy: use change, scanopy_create_credential or \
scanopy_setup_daemon. agent_on_host: run the Issue's checks on that host and repair what they \
show. agent_after_answer: ask the user first, about all such Issues in one message. user: give the \
user the link.\n\
- A check's steps name the hosts they are for in on, and its {slots} stand for the daemon's name, \
address and the like. Where the scanopy command is installed, scanopy daemon diagnose shows the \
state of the right daemon on a host with several.\n\
- Wait for the user's yes before you stop a server that runs, dismiss a host or replace a \
daemon's key.\n\
- Pass an Issue's key in done once its fix is made, or in set_aside with the reason when it can't \
be fixed now. Scanopy starts a scan when every Issue it clears is handled, so never start one \
yourself to check a fix.\n\
- A scan can take from minutes to hours. Call scanopy_fix_issues again later to read what each \
scan cleared. For an Issue it didn't clear, try the next cause.";

/// The most Issues the server sends at once.
const PAGE: usize = 100;

fn key_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({ "type": "object" })
}

fn keys_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({ "type": "array", "items": { "type": "object" } })
}

#[derive(Deserialize, JsonSchema)]
pub struct SetAside {
    /// The Issue's key, as the list gave it.
    #[schemars(schema_with = "key_schema")]
    pub key: Value,
    /// Why it isn't fixed now.
    pub reason: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct FixIssuesArgs {
    /// Lists the Issues of these sites only.
    #[serde(default)]
    #[schemars(schema_with = "ids_schema")]
    pub site_ids: Vec<Uuid>,
    /// One change to make in Scanopy.
    #[serde(default)]
    pub change: Option<change::Change>,
    /// The keys of Issues whose fix is made, as the list gave them.
    #[serde(default)]
    #[schemars(schema_with = "keys_schema")]
    pub done: Vec<Value>,
    /// An Issue that can't be fixed now. A scan no longer waits for it.
    #[serde(default)]
    pub set_aside: Option<SetAside>,
}

/// An open Issue, as the server described it.
#[derive(Clone)]
struct OpenIssue(Value);

impl OpenIssue {
    fn key(&self) -> &Value {
        &self.0["key"]
    }

    fn title(&self) -> &str {
        self.0["issue"].as_str().unwrap_or_default()
    }

    /// The scans whose next finished run clears it.
    fn scans(&self) -> Vec<Uuid> {
        let ids = self.0["cleared_by_scans"].as_array();
        ids.into_iter().flatten().filter_map(uuid).collect()
    }

    fn is_daemon_down(&self) -> bool {
        self.key()["issue_type"] == "DaemonHealth"
    }
}

fn uuid(value: &Value) -> Option<Uuid> {
    value.as_str()?.parse().ok()
}

/// The open Issues, and the text of the checks they name.
async fn open_issues(
    server: &Server,
    site_ids: &[Uuid],
) -> anyhow::Result<(Vec<OpenIssue>, Map<String, Value>)> {
    let (mut issues, mut checks) = (Vec::new(), Map::new());
    loop {
        let arguments = json!({ "site_ids": site_ids, "limit": PAGE, "offset": issues.len() });
        let params = json!({ "name": "scanopy_issues", "arguments": arguments });
        let result: Value = server.call("tools/call", params).await?;
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        if result["isError"] == json!(true) {
            bail!("{text}");
        }
        let mut page: Value = serde_json::from_str(text).context("Can't read the Issues")?;
        let Value::Array(found) = page["issues"].take() else {
            bail!("Can't read the Issues");
        };
        if found.iter().any(|issue| issue["key"].is_null()) {
            bail!("This Scanopy server is too old to fix Issues from here. Upgrade it first");
        }
        if let Value::Object(more) = page["checks"].take() {
            checks.extend(more);
        }
        let is_last = found.is_empty();
        issues.extend(found.into_iter().map(OpenIssue));
        if is_last || issues.len() as u64 >= page["total"].as_u64().unwrap_or_default() {
            return Ok((issues, checks));
        }
    }
}

#[tool_router(router = fix_tools, vis = "pub(super)")]
impl Proxy {
    #[tool(
        name = "scanopy_fix_issues",
        description = "Works through the open Issues. With no arguments it lists them with who fixes each, the checks to run on the host, and the scans that clear them. With change it makes one change in Scanopy. With done or set_aside it records an Issue as handled, and starts a scan once every Issue it clears is handled. Pass one of change, done and set_aside at a time. Changes need a key that may edit scans, credentials or daemons.",
        annotations(title = "Fix Issues", read_only_hint = false, destructive_hint = true)
    )]
    async fn fix_issues(&self, Parameters(args): Parameters<FixIssuesArgs>) -> CallToolResult {
        reply(self.run_fix(args).await)
    }

    async fn run_fix(&self, args: FixIssuesArgs) -> anyhow::Result<Value> {
        let given = [
            args.change.is_some(),
            !args.done.is_empty(),
            args.set_aside.is_some(),
        ];
        if given.into_iter().filter(|given| *given).count() > 1 {
            bail!("Pass one of change, done and set_aside at a time");
        }
        if let Some(change) = args.change {
            return change.apply(self.server.clone(), &self.fixes).await;
        }
        let (open, mut checks) = open_issues(&self.server, &[]).await?;
        let find = |key: &Value| {
            open.iter()
                .find(|issue| issue.key() == key)
                .ok_or_else(|| anyhow!("No open Issue has the key {key}. Call this with no arguments to read the open ones"))
        };
        if !args.done.is_empty() {
            let done = args.done.iter().map(find).collect::<Result<Vec<_>, _>>()?;
            done.iter().for_each(|issue| self.fixes.mark_done(issue));
        }
        if let Some(SetAside { key, reason }) = &args.set_aside {
            self.fixes.set_aside(find(key)?, reason);
        }
        self.fixes.start_ready(&self.server, &open);
        if given.contains(&true) {
            return Ok(json!({ "scans": self.fixes.describe(&open) }));
        }

        let shown = if args.site_ids.is_empty() {
            open.clone()
        } else {
            let (shown, named) = open_issues(&self.server, &args.site_ids).await?;
            checks = named;
            shown
        };
        let (down, others): (Vec<_>, Vec<_>) =
            shown.into_iter().partition(OpenIssue::is_daemon_down);
        let issues: Vec<Value> = down
            .into_iter()
            .chain(others)
            .map(|issue| {
                let status = self.fixes.status(&issue);
                let mut issue = issue.0;
                issue["status"] = json!(status);
                issue
            })
            .collect();
        Ok(json!({
            "issues": issues,
            "scans": self.fixes.describe(&open),
            "checks": checks,
        }))
    }
}
