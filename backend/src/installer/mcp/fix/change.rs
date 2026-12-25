//! The changes an agent makes in Scanopy to clear an Issue.
//!
//! A scan, credential or subnet is edited as the JSON the server sent, so a setting this version
//! doesn't know keeps its value.

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{anyhow, bail};
use cidr::IpCidr;
use rmcp::schemars::{self, JsonSchema, Schema, SchemaGenerator};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{Fixes, open_issues, uuid};
use crate::installer::mcp::connection::Server;
use crate::installer::mcp::setup::{credential, daemon};
use crate::server::credentials::r#impl::types::{CredentialTypeDiscriminants, OsFamily};
use crate::server::daemons::r#impl::base::DaemonOs;
use crate::server::discovery::r#impl::types::RunType;
use crate::server::mcp::tool_routes::ToolRoute;
use crate::server::mcp::tools::{id_schema, ids_schema};

/// The longest prefix of an IPv4 subnet.
const MAX_PREFIX: u8 = 32;

fn cidr_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({ "type": "string", "description": "Such as 10.0.4.0/22." })
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Run a daemon's scan, which takes the daemon off standby. A scan that clears other Issues
    /// starts through done instead.
    WakeDaemon {
        #[schemars(schema_with = "id_schema")]
        daemon_id: Uuid,
    },
    /// Move a scan to another time.
    ScanSchedule {
        #[schemars(schema_with = "id_schema")]
        scan_id: Uuid,
        /// Six fields, seconds first, such as "0 0 2 * * *" for 2:00 every night.
        cron_schedule: String,
    },
    /// How long a scan may run.
    ScanTimeLimit {
        #[schemars(schema_with = "id_schema")]
        scan_id: Uuid,
        minutes: u32,
    },
    /// The size above which a scan sweeps only part of a subnet the daemon is on.
    ScanArpCutoff {
        #[schemars(schema_with = "id_schema")]
        scan_id: Uuid,
        /// A prefix length, such as 14. A lower number scans more addresses.
        prefix: u8,
    },
    /// The subnets a scan sweeps besides those its daemon is on.
    ScanSubnets {
        #[schemars(schema_with = "id_schema")]
        scan_id: Uuid,
        #[serde(default)]
        #[schemars(schema_with = "ids_schema")]
        add: Vec<Uuid>,
        #[serde(default)]
        #[schemars(schema_with = "ids_schema")]
        remove: Vec<Uuid>,
    },
    /// Where a credential is used.
    CredentialTargets {
        #[schemars(schema_with = "id_schema")]
        credential_id: Uuid,
        #[serde(default)]
        #[schemars(schema_with = "ids_schema")]
        add_host_ids: Vec<Uuid>,
        #[serde(default)]
        #[schemars(schema_with = "ids_schema")]
        remove_host_ids: Vec<Uuid>,
        #[serde(default)]
        #[schemars(schema_with = "ids_schema")]
        add_site_ids: Vec<Uuid>,
        #[serde(default)]
        #[schemars(schema_with = "ids_schema")]
        remove_site_ids: Vec<Uuid>,
    },
    /// A credential's own settings, such as its port, user name or secret file. Only the ones
    /// given change.
    CredentialSettings {
        #[schemars(schema_with = "id_schema")]
        credential_id: Uuid,
        /// Fields that aren't secret, by id. scanopy_create_credential lists a type's fields.
        #[serde(default)]
        fields: Map<String, Value>,
        /// For each secret field, by id, the path of the file on the daemon's host that holds it.
        /// The user creates the file. A daemon in Docker can't read it.
        #[serde(default)]
        files: BTreeMap<String, String>,
        /// The operating system of the daemon that reads the files.
        #[serde(default)]
        #[schemars(schema_with = "credential::os_schema")]
        daemon_os: Option<OsFamily>,
        /// The SSH login credential this one runs over.
        #[serde(default)]
        #[schemars(schema_with = "id_schema")]
        login_credential_id: Option<Uuid>,
    },
    /// Keep hosts only another device reported.
    ConfirmHosts {
        #[schemars(schema_with = "ids_schema")]
        host_ids: Vec<Uuid>,
    },
    /// Hide hosts only another device reported. Ask the user first.
    DismissHosts {
        #[schemars(schema_with = "ids_schema")]
        host_ids: Vec<Uuid>,
    },
    /// Accept the address ranges Scanopy assumed.
    ConfirmSubnets {
        #[schemars(schema_with = "ids_schema")]
        subnet_ids: Vec<Uuid>,
    },
    /// Replace an assumed address range with the right one, which confirms it too.
    CorrectSubnet {
        #[schemars(schema_with = "id_schema")]
        subnet_id: Uuid,
        #[schemars(schema_with = "cidr_schema")]
        cidr: IpCidr,
    },
    /// Give a daemon a new key and return the command that installs it. The old key stops working
    /// at once. Ask the user first.
    ReplaceDaemonKey {
        #[schemars(schema_with = "id_schema")]
        daemon_id: Uuid,
        /// The operating system of the daemon's host. Required with ssh_host.
        #[serde(default)]
        #[schemars(schema_with = "daemon::os_schema")]
        os: Option<DaemonOs>,
        /// The daemon's host, as host or user@host. Leave it out when it is this machine.
        #[serde(default)]
        ssh_host: Option<String>,
        /// The daemon runs in Docker. Its host must have scanopy-daemon/docker-compose.yml in the
        /// home folder. If the first line of that file doesn't name this daemon's id, ask the user
        /// whether it is this daemon's before you call this. Never print the file: it holds the key.
        #[serde(default)]
        docker: bool,
    },
}

const MARK_DONE: &str =
    "Pass the Issue's key to the done action once everything it needs is changed.";

impl Change {
    pub async fn apply(self, server: Arc<Server>, fixes: &Fixes) -> anyhow::Result<Value> {
        let changed = match self {
            Self::WakeDaemon { daemon_id } => return wake(&server, fixes, daemon_id).await,
            Self::ReplaceDaemonKey {
                daemon_id,
                os,
                ssh_host,
                docker,
            } => {
                return daemon::replace_key(server, daemon_id, os, ssh_host.as_deref(), docker)
                    .await;
            }
            Self::ScanSchedule {
                scan_id,
                cron_schedule,
            } => {
                edit(&server, SCAN, scan_id, |scan| {
                    let run_type = serde_json::from_value(scan["run_type"].clone());
                    if !matches!(run_type, Ok(RunType::Scheduled { .. })) {
                        bail!("This scan has no schedule");
                    }
                    scan["run_type"]["cron_schedule"] = json!(cron_schedule);
                    Ok(json!({ "schedule": cron_schedule }))
                })
                .await?
            }
            Self::ScanTimeLimit { scan_id, minutes } => {
                if minutes == 0 {
                    bail!("A scan needs at least one minute");
                }
                let seconds = u64::from(minutes) * 60;
                set_scan_setting(&server, scan_id, "max_discovery_duration", json!(seconds)).await?
            }
            Self::ScanArpCutoff { scan_id, prefix } => {
                if prefix > MAX_PREFIX {
                    bail!("A prefix is at most {MAX_PREFIX}");
                }
                set_scan_setting(&server, scan_id, "arp_scan_cutoff", json!(prefix)).await?
            }
            Self::ScanSubnets {
                scan_id,
                add,
                remove,
            } => {
                edit(&server, SCAN, scan_id, |scan| {
                    let Some(listed) = scan["discovery_type"].get_mut("subnet_ids") else {
                        bail!("This scan takes no subnets");
                    };
                    let subnets = with(listed, &add, &remove);
                    // Null scans the subnets the daemon is on, and nothing else.
                    *listed = match subnets.as_slice() {
                        [] => Value::Null,
                        subnets => json!(subnets),
                    };
                    Ok(json!({ "subnet_ids": listed }))
                })
                .await?
            }
            Self::CredentialTargets {
                credential_id,
                add_host_ids,
                remove_host_ids,
                add_site_ids,
                remove_site_ids,
            } => {
                edit(&server, CREDENTIAL, credential_id, |credential| {
                    let sites = with(
                        &credential["assigned_site_ids"],
                        &add_site_ids,
                        &remove_site_ids,
                    );
                    let mut hosts = credential["host_assignments"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    // A host that stays keeps the addresses the credential is limited to.
                    hosts.retain(|host| {
                        uuid(&host["host_id"]).is_none_or(|id| !remove_host_ids.contains(&id))
                    });
                    for id in add_host_ids {
                        if !hosts.iter().any(|host| uuid(&host["host_id"]) == Some(id)) {
                            hosts.push(json!({ "host_id": id, "ip_address_ids": null }));
                        }
                    }
                    credential["assigned_site_ids"] = json!(sites);
                    credential["host_assignments"] = json!(hosts);
                    Ok(json!({ "site_ids": sites, "hosts": hosts }))
                })
                .await?
            }
            Self::CredentialSettings {
                credential_id,
                fields,
                files,
                daemon_os,
                login_credential_id,
            } => {
                edit(&server, CREDENTIAL, credential_id, |credential| {
                    let own_type: CredentialTypeDiscriminants =
                        serde_json::from_value(credential["credential_type"]["type"].clone())
                            .map_err(|_| {
                                anyhow!("This version of scanopy doesn't know the credential's type. Upgrade scanopy")
                            })?;
                    let changed: Vec<String> = fields.keys().chain(files.keys()).cloned().collect();
                    let reads_files = !files.is_empty();
                    let settings = credential::credential_body(own_type, fields, &files)?;
                    if let (Value::Object(own), Value::Object(settings)) =
                        (&mut credential["credential_type"], settings)
                    {
                        own.extend(settings);
                    }
                    if let Some(os) = daemon_os {
                        credential["daemon_os"] = json!(os);
                    } else if reads_files && credential["daemon_os"].is_null() {
                        credential["daemon_os"] = json!(OsFamily::default());
                    }
                    if let Some(login) = login_credential_id {
                        credential["login_credential_id"] = json!(login);
                    }
                    Ok(json!({
                        "fields": changed,
                        "daemon_os": credential["daemon_os"],
                        "login_credential_id": credential["login_credential_id"],
                    }))
                })
                .await?
            }
            Self::ConfirmHosts { host_ids } => {
                settle(&server, ToolRoute::ConfirmHosts, "confirmed_hosts", &host_ids).await?
            }
            Self::DismissHosts { host_ids } => {
                settle(&server, ToolRoute::DismissHosts, "dismissed_hosts", &host_ids).await?
            }
            Self::ConfirmSubnets { subnet_ids } => {
                settle(
                    &server,
                    ToolRoute::ConfirmSubnets,
                    "confirmed_subnets",
                    &subnet_ids,
                )
                .await?
            }
            Self::CorrectSubnet { subnet_id, cidr } => {
                edit(&server, SUBNET, subnet_id, |subnet| {
                    subnet["cidr"] = json!(cidr);
                    Ok(json!({ "cidr": cidr }))
                })
                .await?
            }
        };
        Ok(json!({ "changed": changed, "next": MARK_DONE }))
    }
}

type Routes = (ToolRoute, ToolRoute);
const SCAN: Routes = (ToolRoute::Scan, ToolRoute::SaveScan);
const CREDENTIAL: Routes = (ToolRoute::Credential, ToolRoute::SaveCredential);
const SUBNET: Routes = (ToolRoute::Subnet, ToolRoute::SaveSubnet);

/// Reads a record, changes it and saves it. `change` returns what it changed.
async fn edit(
    server: &Server,
    (read, save): Routes,
    id: Uuid,
    change: impl FnOnce(&mut Value) -> anyhow::Result<Value>,
) -> anyhow::Result<Value> {
    let mut record: Value = server.api(read, Some(id), &[], None).await?;
    let changed = change(&mut record)?;
    let _: Value = server.api(save, Some(id), &[], Some(&record)).await?;
    Ok(changed)
}

async fn set_scan_setting(
    server: &Server,
    scan_id: Uuid,
    setting: &str,
    value: Value,
) -> anyhow::Result<Value> {
    edit(server, SCAN, scan_id, |scan| {
        let Some(settings) = scan["discovery_type"].get_mut("scan_settings") else {
            bail!("This scan has no such setting");
        };
        settings[setting] = value.clone();
        Ok(json!({ setting: value }))
    })
    .await
}

/// `listed` with `add` and without `remove`.
fn with(listed: &Value, add: &[Uuid], remove: &[Uuid]) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = listed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(uuid)
        .collect();
    ids.retain(|id| !remove.contains(id));
    for id in add {
        if !ids.contains(id) {
            ids.push(*id);
        }
    }
    ids
}

async fn settle(
    server: &Server,
    route: ToolRoute,
    name: &str,
    ids: &[Uuid],
) -> anyhow::Result<Value> {
    let settled: Vec<Value> = server.api(route, None, &[], Some(&json!(ids))).await?;
    let ids: Vec<&Value> = settled.iter().map(|record| &record["id"]).collect();
    Ok(json!({ name: ids }))
}

const LEAVES_STANDBY: &str = "The daemon leaves standby when it next contacts Scanopy. Read the open Issues again in a few minutes.";

/// Starts one of the daemon's scans, unless `done` already has. A scan other Issues wait for is left
/// to `done`.
async fn wake(server: &Server, fixes: &Fixes, daemon_id: Uuid) -> anyhow::Result<Value> {
    let query = [
        ("daemon_ids", daemon_id.to_string()),
        ("historical", "false".to_string()),
    ];
    let scans: Vec<Value> = server.api(ToolRoute::Scans, None, &query, None).await?;
    let is_under_way = |scan: &&Value| uuid(&scan["id"]).is_some_and(|id| fixes.is_under_way(id));
    if let Some(scan) = scans.iter().find(is_under_way) {
        return Ok(json!({ "under_way": scan["name"], "next": LEAVES_STANDBY }));
    }
    let open = open_issues(server, &[]).await?.issues;
    let mut held = Vec::new();
    for scan in &scans {
        let Some(id) = uuid(&scan["id"]) else {
            continue;
        };
        let waiting_for = fixes.waiting_for(id, &open);
        if !waiting_for.is_empty() {
            held.extend(waiting_for);
            continue;
        }
        let _: Value = server
            .api(ToolRoute::StartScan, None, &[], Some(&json!(id)))
            .await?;
        return Ok(json!({ "started": scan["name"], "next": LEAVES_STANDBY }));
    }
    if held.is_empty() {
        bail!("This daemon has no scan to run. Create one in Scanopy under Scans");
    }
    bail!(
        "The daemon's scans wait for other Issues: {}. Fix those, and the daemon wakes when their scan starts",
        held.join(", ")
    )
}
