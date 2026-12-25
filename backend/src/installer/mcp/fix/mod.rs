//! `scanopy_fix_issues`: lists the open Issues with what clears them, changes what an agent can
//! change in Scanopy, and runs each scan once its Issues are handled.
//!
//! The server says who fixes an Issue, which checks find its cause and which scans clear it. This
//! passes that on as it came, so a type or action newer than this version reaches the agent too.

mod change;
mod scans;
#[cfg(all(test, unix))]
mod tests;

use anyhow::{Context, bail};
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
use crate::server::issues::types::IssueDiscriminants;
use crate::server::mcp::shape::fit;
use crate::server::mcp::tool_routes::ToolRoute;
use crate::server::mcp::tools::{id_schema, ids_schema};

pub const INSTRUCTIONS: &str = "\n\n\
Fixing Issues:\n\
- Start with scanopy_fix_issues and no action. Find the cause of each Issue you can fix, tell the \
user in one message what you will change, then fix them all before you report.\n\
- fixed_by says who makes the fix. agent_in_scanopy: use the change action, scanopy_create_credential or \
scanopy_setup_daemon. agent_on_host: run the Issue's checks on that host, tell the user the \
repair, then make it. agent_after_answer: ask the user first, about all such Issues in one message. user: give the \
user the link.\n\
- A check's steps name the hosts they are for in on, and its {slots} stand for the daemon's name, \
address and the like. The daemon_commands action returns, for each way a daemon can be installed, the \
upgrade steps and in restart the command for {restart_command}. {log_command} reads the end of the daemon's \
log: docker logs for one in Docker, else its log file. Where the scanopy command is installed, scanopy daemon diagnose shows the \
state of the right daemon on a host with several.\n\
- Wait for the user's yes before you stop a server that runs, dismiss a host or replace a \
daemon's key.\n\
- Pass an Issue's key to the done action once its fix is made, or to set_aside with the reason when it can't \
be fixed now. Scanopy starts a scan when every Issue it clears is handled, so never start one \
yourself to check a fix.\n\
- A scan can take from minutes to hours. Call scanopy_fix_issues again later to read what each \
scan cleared. For an Issue it didn't clear, try the next cause.";

const TELL_THE_USER: &str = "Find the cause of each Issue you can fix. Then tell the user in one message what you will change, before the first change in Scanopy or on a host.";

const NOT_OPEN: &str = "No open Issue has the keys in not_open. One the list showed before has cleared. For any other key, call this with no action and copy the key from the list.";

/// The most Issues the server sends at once.
const PAGE: usize = 100;

fn key_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({ "type": "object" })
}

fn keys_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({ "type": "array", "items": { "type": "object" } })
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// List the open Issues, daemons that are down first.
    List {
        /// The Issues of these sites only.
        #[serde(default)]
        #[schemars(schema_with = "ids_schema")]
        site_ids: Vec<Uuid>,
        /// How many Issues to skip, to read on after a long list was cut.
        #[serde(default)]
        offset: usize,
    },
    /// Read the commands that restart or upgrade a daemon on its host.
    DaemonCommands {
        #[schemars(schema_with = "id_schema")]
        daemon_id: Uuid,
    },
    /// Make one change in Scanopy. Before the first one, write the user a message that names every
    /// change you will make.
    Change { change: change::Change },
    /// Record Issues as fixed.
    Done {
        /// The Issues' keys, as the list gave them.
        #[schemars(schema_with = "keys_schema")]
        keys: Vec<Value>,
    },
    /// Record an Issue that can't be fixed now. A scan no longer waits for it.
    SetAside {
        /// The Issue's key, as the list gave it.
        #[schemars(schema_with = "key_schema")]
        key: Value,
        /// Why it isn't fixed now.
        reason: String,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FixIssuesArgs {
    /// Leave it out to list every open Issue.
    #[serde(default)]
    pub action: Option<Action>,
}

/// An open Issue, as the server described it.
#[derive(Clone)]
struct ListedIssue(Value);

impl ListedIssue {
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
        self.key()["issue_type"] == json!(IssueDiscriminants::DaemonHealth)
    }
}

fn uuid(value: &Value) -> Option<Uuid> {
    value.as_str()?.parse().ok()
}

/// What the server lists as open.
struct OpenIssues {
    issues: Vec<ListedIssue>,
    /// The text of the checks the Issues name.
    checks: Map<String, Value>,
    /// Issues the server left out because one alone is over its size limit.
    too_large: usize,
}

async fn open_issues(server: &Server, site_ids: &[Uuid]) -> anyhow::Result<OpenIssues> {
    let mut open = OpenIssues {
        issues: Vec::new(),
        checks: Map::new(),
        too_large: 0,
    };
    loop {
        let offset = open.issues.len() + open.too_large;
        let arguments = json!({ "site_ids": site_ids, "limit": PAGE, "offset": offset });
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
            open.checks.extend(more);
        }
        let total = page["total"].as_u64().unwrap_or_default() as usize;
        if found.is_empty() && offset < total {
            open.too_large += 1;
        }
        open.issues.extend(found.into_iter().map(ListedIssue));
        if open.issues.len() + open.too_large >= total {
            return Ok(open);
        }
    }
}

#[tool_router(router = fix_tools, vis = "pub(super)")]
impl Proxy {
    #[tool(
        name = "scanopy_fix_issues",
        description = "Works through the open Issues. With no action it lists them with who fixes each, the checks to run on the host, and the scans that clear them. The change action makes one change in Scanopy. The done and set_aside actions record an Issue as handled, and start a scan once every Issue it clears is handled. Changes need a key that may edit scans, credentials or daemons.",
        annotations(title = "Fix Issues", read_only_hint = false, destructive_hint = true)
    )]
    async fn fix_issues(&self, Parameters(args): Parameters<FixIssuesArgs>) -> CallToolResult {
        reply(self.run_fix(args.action).await)
    }

    async fn run_fix(&self, action: Option<Action>) -> anyhow::Result<Value> {
        let no_filter = Action::List {
            site_ids: Vec::new(),
            offset: 0,
        };
        match action.unwrap_or(no_filter) {
            Action::List { site_ids, offset } => self.list(&site_ids, offset).await,
            Action::DaemonCommands { daemon_id } => {
                self.server
                    .api(ToolRoute::DaemonUpgradeCommand, Some(daemon_id), &[], None)
                    .await
            }
            Action::Change { change } => change.apply(self.server.clone(), &self.fixes).await,
            Action::Done { keys } => {
                let open = open_issues(&self.server, &[]).await?.issues;
                let mut not_open = Vec::new();
                for key in keys {
                    match find(&open, &key) {
                        Some(issue) => self.fixes.mark_done(issue),
                        None => not_open.push(key),
                    }
                }
                self.start_scans(&open, not_open)
            }
            Action::SetAside { key, reason } => {
                let open = open_issues(&self.server, &[]).await?.issues;
                let mut not_open = Vec::new();
                match find(&open, &key) {
                    Some(issue) => self.fixes.set_aside(issue, &reason),
                    None => not_open.push(key),
                }
                self.start_scans(&open, not_open)
            }
        }
    }

    /// Starts the scans that are ready. `not_open` holds the keys the call named that no open Issue
    /// has: a fix on a host can clear its Issue before the agent records it.
    fn start_scans(&self, open: &[ListedIssue], not_open: Vec<Value>) -> anyhow::Result<Value> {
        self.fixes.start_ready(&self.server, open);
        let scans = json!(self.fixes.describe(open));
        let mut answer = Map::from_iter([("scans".to_string(), scans)]);
        if !not_open.is_empty() {
            answer.insert("not_open".to_string(), json!(not_open));
            answer.insert("note".to_string(), json!(NOT_OPEN));
        }
        Ok(serde_json::from_str(&fit(answer))?)
    }

    async fn list(&self, site_ids: &[Uuid], offset: usize) -> anyhow::Result<Value> {
        let open = open_issues(&self.server, &[]).await?;
        self.fixes.start_ready(&self.server, &open.issues);
        let scans = self.fixes.describe(&open.issues);
        let shown = if site_ids.is_empty() {
            open
        } else {
            open_issues(&self.server, site_ids).await?
        };
        let total = shown.issues.len();
        let (down, others): (Vec<_>, Vec<_>) = shown
            .issues
            .into_iter()
            .partition(ListedIssue::is_daemon_down);
        let issues: Vec<Value> = down
            .into_iter()
            .chain(others)
            .skip(offset)
            .map(|issue| {
                let status = self.fixes.status(&issue);
                let mut issue = issue.0;
                issue["status"] = json!(status);
                issue
            })
            .collect();
        let mut answer = Map::from_iter([
            ("total".to_string(), json!(total)),
            ("offset".to_string(), json!(offset)),
            ("issues".to_string(), json!(issues)),
            ("scans".to_string(), json!(scans)),
            ("checks".to_string(), json!(shown.checks)),
        ]);
        if total > 0 && self.fixes.is_empty() {
            answer.insert("next".to_string(), json!(TELL_THE_USER));
        }
        if shown.too_large > 0 {
            let note = format!(
                "{} more, too large to list. The user finds them in Scanopy.",
                shown.too_large
            );
            answer.insert("too_large".to_string(), json!(note));
        }
        Ok(serde_json::from_str(&fit(answer))?)
    }
}

fn find<'a>(open: &'a [ListedIssue], key: &Value) -> Option<&'a ListedIssue> {
    open.iter().find(|issue| issue.key() == key)
}
