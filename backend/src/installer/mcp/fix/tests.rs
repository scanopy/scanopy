//! The fix tool against a Scanopy that runs scans on demand.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, Uri};
use serde_json::{Value, json};
use strum::IntoEnumIterator;
use uuid::Uuid;

use super::{Action, FixIssuesArgs, change::Change};
use crate::installer::mcp::connection::{Connection, Server};
use crate::installer::mcp::proxy::Proxy;
use crate::server::credentials::r#impl::base::{Credential, CredentialBase};
use crate::server::credentials::r#impl::types::{
    CredentialType, CredentialTypeDiscriminants, OsFamily, SecretValue,
};
use crate::server::discovery::r#impl::{
    base::{Discovery, DiscoveryBase},
    scan_settings::ScanSettings,
    types::{DiscoveryType, RunType},
};
use crate::server::mcp::shape::MAX_ANSWER_BYTES;
use crate::server::mcp::tool_routes::ToolRoute;
use crate::server::shared::storage::traits::Storable;
use crate::server::subnets::r#impl::base::Subnet;

#[derive(Default)]
struct Scanopy {
    issues: Vec<Value>,
    /// The scan and the run of each active session.
    sessions: Vec<(Uuid, Uuid)>,
    starts: Vec<Uuid>,
    /// How the next runs end, in order. One that isn't listed finishes with no warnings.
    endings: VecDeque<Value>,
    ended: Vec<Value>,
    /// Answers for one record, and what was saved to it.
    record: Value,
    saved: Option<Value>,
    /// Routes that answer with an error.
    refused: Vec<ToolRoute>,
    /// Every call but the reads of the Issues, in order.
    calls: Vec<ToolRoute>,
    /// Issues too large for the server to send, by position.
    too_large: Vec<usize>,
}

impl Scanopy {
    /// Ends the scan's active run.
    fn end(&mut self, scan: Uuid) {
        let at = self.sessions.iter().position(|(own, _)| *own == scan);
        let (_, session) = self.sessions.remove(at.expect("the scan runs"));
        let mut results = self
            .endings
            .pop_front()
            .unwrap_or(json!({ "phase": "Complete", "warnings": [] }));
        results["session_id"] = json!(session);
        self.ended
            .push(json!({ "run_type": { "type": "Historical", "results": results } }));
    }

    fn answer(&mut self, route: ToolRoute, body: Value) -> Value {
        match route {
            ToolRoute::RunningScans => self
                .sessions
                .iter()
                .map(|(scan, session)| json!({ "discovery_id": scan, "session_id": session }))
                .collect(),
            ToolRoute::StartScan => {
                let scan: Uuid = serde_json::from_value(body).unwrap();
                let session = Uuid::new_v4();
                self.starts.push(scan);
                self.sessions.push((scan, session));
                json!({ "session_id": session, "daemon_id": Uuid::nil() })
            }
            ToolRoute::Scans => json!(self.ended),
            ToolRoute::Daemon => json!({ "id": Uuid::nil(), "api_key_id": Uuid::nil() }),
            ToolRoute::ConfirmHosts | ToolRoute::DismissHosts | ToolRoute::ConfirmSubnets => {
                let ids: Vec<Uuid> = serde_json::from_value(body).unwrap();
                ids.iter().map(|id| json!({ "id": id })).collect()
            }
            ToolRoute::Scan | ToolRoute::Credential | ToolRoute::Subnet => self.record.clone(),
            ToolRoute::SaveScan | ToolRoute::SaveCredential | ToolRoute::SaveSubnet => {
                self.saved = Some(body.clone());
                body
            }
            route => unreachable!("no fix test calls {route:?}"),
        }
    }
}

struct Session {
    scanopy: Arc<Mutex<Scanopy>>,
    proxy: Proxy,
}

impl Session {
    async fn open(issues: Vec<Value>) -> Self {
        let scanopy = Arc::new(Mutex::new(Scanopy {
            issues,
            ..Default::default()
        }));
        let state = scanopy.clone();
        let app =
            Router::new().fallback(move |method: Method, uri: Uri, body: String| async move {
                let body: Value = serde_json::from_str(&body).unwrap_or_default();
                let mut scanopy = state.lock().unwrap();
                if uri.path() == "/mcp" {
                    let offset = body["params"]["arguments"]["offset"].as_u64().unwrap() as usize;
                    let issues: Vec<&Value> = (offset..scanopy.issues.len())
                        .take_while(|at| !scanopy.too_large.contains(at))
                        .map(|at| &scanopy.issues[at])
                        .collect();
                    let text =
                        json!({ "total": scanopy.issues.len(), "issues": issues, "checks": {} });
                    let content = json!([{ "type": "text", "text": text.to_string() }]);
                    return (
                        StatusCode::OK,
                        json!({ "result": { "content": content } }).to_string(),
                    );
                }
                let id = uri.path().split('/').find_map(|part| part.parse().ok());
                let route = ToolRoute::iter()
                    .find(|route| route.method() == method && route.path(id) == uri.path())
                    .unwrap();
                scanopy.calls.push(route);
                if scanopy.refused.contains(&route) {
                    return (
                        StatusCode::FORBIDDEN,
                        json!({ "error": "Refused" }).to_string(),
                    );
                }
                (
                    StatusCode::OK,
                    json!({ "data": scanopy.answer(route, body) }).to_string(),
                )
            });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let connection = Connection {
            server_url: format!("http://{address}").parse().unwrap(),
            key: "scp_m_test".to_string(),
            accepted_certificate: None,
        };
        let server: Arc<Server> = Arc::new(connection.open().unwrap());
        Self {
            scanopy,
            proxy: Proxy::new(server),
        }
    }

    async fn call(&self, action: Action) -> Value {
        self.proxy.run_fix(Some(action)).await.unwrap()
    }

    /// Makes `change` and returns what it saved.
    async fn saved(&self, change: Change) -> Value {
        self.call(Action::Change { change }).await;
        self.scanopy.lock().unwrap().saved.take().unwrap()
    }

    async fn done(&self, issue: &Value) -> Value {
        self.call(Action::Done {
            keys: vec![issue["key"].clone()],
        })
        .await
    }

    async fn list(&self) -> Value {
        self.proxy.run_fix(None).await.unwrap()
    }

    fn starts(&self) -> Vec<Uuid> {
        self.scanopy.lock().unwrap().starts.clone()
    }

    /// Waits for `is_so`, and fails after five seconds.
    async fn until(&self, what: &str, is_so: impl Fn(&Scanopy) -> bool) {
        for _ in 0..250 {
            if is_so(&self.scanopy.lock().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("never happened: {what}");
    }

    /// Waits until the list shows `scan` in `state`.
    async fn until_scan_is(&self, scan: Uuid, state: &str) -> Value {
        for _ in 0..250 {
            let list = self.list().await;
            let scans = list["scans"].as_array().unwrap();
            let found = scans.iter().find(|s| s["scan_id"] == json!(scan));
            if let Some(found) = found.filter(|s| s["state"] == state) {
                return found.clone();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the scan never was {state}");
    }

    /// Long enough for a scan that should not start to have started.
    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn warning(code: &str, scans: &[Uuid]) -> Value {
    json!({
        "key": { "type": "RunWarning", "daemon_id": Uuid::nil(), "code": code },
        "issue": code,
        "cleared_by_scans": scans,
    })
}

#[tokio::test]
async fn a_scan_starts_once_after_its_last_issue_is_handled() {
    let scan = Uuid::new_v4();
    let issues = ["A", "B", "C"].map(|code| warning(code, &[scan]));
    let session = Session::open(issues.to_vec()).await;

    let held = session.done(&issues[0]).await;
    assert_eq!(held["scans"][0]["waits_for"], json!(["B", "C"]));
    session
        .call(Action::SetAside {
            key: issues[1]["key"].clone(),
            reason: "needs new hardware".to_string(),
        })
        .await;
    session.settle().await;
    assert!(session.starts().is_empty());

    session.done(&issues[2]).await;
    session
        .until("the scan starts", |s| !s.starts.is_empty())
        .await;
    // Reading and marking again while it runs starts nothing.
    let running = session.list().await;
    assert_eq!(running["scans"][0]["waits_for"], Value::Null);
    session.settle().await;
    assert_eq!(session.starts(), [scan]);

    let still_there = json!({ "phase": "Complete", "warnings": [{ "code": "C" }] });
    {
        let mut scanopy = session.scanopy.lock().unwrap();
        scanopy.endings.push_back(still_there);
        scanopy.end(scan);
    }
    let finished = session.until_scan_is(scan, "finished").await;
    let cleared = |code: &str| {
        let results = finished["results"].as_array().unwrap();
        let found = results.iter().find(|r| r["key"]["code"] == code);
        found.map(|r| r["cleared"].clone())
    };
    assert_eq!(cleared("A"), Some(json!(true)));
    assert_eq!(cleared("B"), None, "set aside, so no fix to judge");
    assert_eq!(cleared("C"), Some(json!(false)));
    assert_eq!(session.starts(), [scan]);
}

/// A fix on a host can clear its Issue before the agent records it, so recording it is no error and
/// the other Issues of the call still count.
#[tokio::test]
async fn an_issue_that_cleared_first_leaves_the_others_recorded() {
    let set_aside = |key| Action::SetAside {
        key,
        reason: "Later".to_string(),
    };
    let scan = Uuid::new_v4();
    let cleared = warning("A", &[]);
    let fixed = warning("B", &[scan]);
    let session = Session::open(vec![fixed.clone()]).await;

    let keys = vec![cleared["key"].clone(), fixed["key"].clone()];
    let answer = session.call(Action::Done { keys }).await;
    assert_eq!(answer["not_open"], json!([cleared["key"]]));
    session
        .until("the scan starts", |s| !s.starts.is_empty())
        .await;
    assert_eq!(session.starts(), [scan]);

    let answer = session.call(set_aside(cleared["key"].clone())).await;
    assert_eq!(answer["not_open"], json!([cleared["key"]]));
}

/// A site filter beside the action instead of in it would list every site.
#[test]
fn a_misplaced_argument_is_refused() {
    let id = Uuid::new_v4();
    for misplaced in [
        json!({ "site_ids": [id] }),
        json!({ "action": { "type": "list", "site_id": id } }),
        json!({ "action": { "type": "change", "change": {
            "type": "credential_targets", "credential_id": id, "remove_hosts": [id],
        } } }),
    ] {
        let read = serde_json::from_value::<FixIssuesArgs>(misplaced.clone());
        assert!(read.is_err(), "{misplaced}");
    }
}

#[tokio::test]
async fn an_issue_found_since_holds_the_scan() {
    let scan = Uuid::new_v4();
    let fixed = warning("A", &[scan]);
    let session = Session::open(vec![fixed.clone()]).await;
    // A run from before the fix keeps the scan waiting, and a new Issue arrives meanwhile.
    let earlier = (scan, Uuid::new_v4());
    session.scanopy.lock().unwrap().sessions.push(earlier);
    session.done(&fixed).await;
    let found = warning("B", &[scan]);
    {
        let mut scanopy = session.scanopy.lock().unwrap();
        scanopy.issues.push(found.clone());
        scanopy.end(scan);
    }
    session.settle().await;
    assert!(session.starts().is_empty());

    session.done(&found).await;
    session
        .until("the scan starts", |s| !s.starts.is_empty())
        .await;
    assert_eq!(session.starts(), [scan]);
}

#[tokio::test]
async fn a_fix_made_during_a_run_gets_a_run_of_its_own() {
    let scan = Uuid::new_v4();
    let issues = [warning("A", &[scan]), warning("B", &[scan])];
    let session = Session::open(vec![issues[0].clone()]).await;
    session.done(&issues[0]).await;
    session
        .until("the first run", |s| s.starts.len() == 1)
        .await;

    let found = issues[1].clone();
    session.scanopy.lock().unwrap().issues = vec![found.clone()];
    session.done(&found).await;
    session.settle().await;
    assert_eq!(session.starts().len(), 1);

    session.scanopy.lock().unwrap().end(scan);
    session
        .until("the second run", |s| s.starts.len() == 2)
        .await;
    session.scanopy.lock().unwrap().end(scan);
    let finished = session.until_scan_is(scan, "finished").await;
    assert_eq!(session.starts().len(), 2);
    let judged = finished["results"].as_array().unwrap();
    assert_eq!(judged.len(), 2, "the first run's verdict stays: {finished}");
}

#[tokio::test]
async fn a_scan_is_judged_by_its_own_run() {
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
    let issue = warning("A", &[first, second]);
    let session = Session::open(vec![issue.clone()]).await;
    session.done(&issue).await;
    session.until("both start", |s| s.starts.len() == 2).await;
    {
        let mut scanopy = session.scanopy.lock().unwrap();
        let still_there = json!({ "phase": "Complete", "warnings": [{ "code": "A" }] });
        scanopy.endings.push_back(still_there);
        scanopy.end(first);
        scanopy.end(second);
    }
    let first = session.until_scan_is(first, "finished").await;
    let second = session.until_scan_is(second, "finished").await;
    assert_eq!(first["results"][0]["cleared"], json!(false));
    assert_eq!(second["results"][0]["cleared"], json!(true));
    let status = session.list().await["issues"][0]["status"].clone();
    assert!(
        status.as_str().unwrap().starts_with("not cleared"),
        "{status}"
    );
}

#[tokio::test]
async fn a_busy_daemon_doesnt_fail_a_fix() {
    let scan = Uuid::new_v4();
    let issue = json!({
        "key": { "type": "FailedScans", "daemon_id": Uuid::nil(), "reason": "WatchdogTimeout" },
        "issue": "Scan failed",
        "cleared_by_scans": [scan],
    });
    let session = Session::open(vec![issue.clone()]).await;
    session.done(&issue).await;
    session
        .until("the first run", |s| s.starts.len() == 1)
        .await;
    {
        let mut scanopy = session.scanopy.lock().unwrap();
        let busy = json!({ "phase": "Failed", "reason": "DaemonBusy", "warnings": [] });
        scanopy.endings.push_back(busy);
        scanopy.end(scan);
    }
    session.until("another run", |s| s.starts.len() == 2).await;
    session.scanopy.lock().unwrap().end(scan);
    let finished = session.until_scan_is(scan, "finished").await;
    assert_eq!(finished["results"][0]["cleared"], json!(true));
}

/// A newer server names types, actions and settings this version has never heard of.
#[tokio::test]
async fn what_a_newer_server_sends_passes_through() {
    let issue = json!({
        "key": { "type": "FromTheFuture", "id": 7 },
        "issue": "Something new",
        "fix": { "fixed_by": "someone_new", "link": "https://scanopy.example/new" },
    });
    let session = Session::open(vec![issue.clone()]).await;
    let mut listed = session.list().await["issues"][0].take();
    listed.as_object_mut().unwrap().remove("status");
    assert_eq!(listed, issue);
    session.done(&issue).await;

    let id = Uuid::new_v4();
    let record = json!({
        "id": id,
        "new_setting": { "kept": true },
        "discovery_type": { "type": "Unified", "subnet_ids": [id], "scan_settings": { "newer": 1 } },
    });
    session.scanopy.lock().unwrap().record = record.clone();
    let mut expected = record.clone();
    expected["discovery_type"]["scan_settings"]["arp_scan_cutoff"] = json!(14);
    let cutoff = Change::ScanArpCutoff {
        scan_id: id,
        prefix: 14,
    };
    assert_eq!(session.saved(cutoff).await, expected);

    let mut expected = record;
    expected["discovery_type"]["subnet_ids"] = Value::Null;
    let without = Change::ScanSubnets {
        scan_id: id,
        add: Vec::new(),
        remove: vec![id],
    };
    assert_eq!(session.saved(without).await, expected);
}

#[tokio::test]
async fn a_credential_keeps_what_a_change_leaves_out() {
    let (kept, removed, added) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let address = Uuid::new_v4();
    let session = Session::open(Vec::new()).await;
    session.scanopy.lock().unwrap().record = json!({
        "credential_type": { "type": "SnmpV2c", "community": { "mode": "Value", "value": "********" } },
        "assigned_site_ids": [],
        "host_assignments": [
            { "host_id": kept, "ip_address_ids": [address] },
            { "host_id": removed, "ip_address_ids": null },
        ],
    });
    let change: Change = serde_json::from_value(json!({
        "type": "credential_targets",
        "credential_id": Uuid::new_v4(),
        "add_host_ids": [kept, added],
        "remove_host_ids": [removed],
    }))
    .unwrap();
    let saved = session.saved(change).await;
    assert_eq!(
        saved["host_assignments"],
        json!([
            { "host_id": kept, "ip_address_ids": [address] },
            { "host_id": added, "ip_address_ids": null },
        ])
    );

    // A secret in the chat is refused before anything is saved.
    let change: Change = serde_json::from_value(json!({
        "type": "credential_settings",
        "credential_id": Uuid::new_v4(),
        "fields": { "community": "public" },
    }))
    .unwrap();
    let refused = session.proxy.run_fix(Some(Action::Change { change }));
    assert!(refused.await.is_err());
    assert!(session.scanopy.lock().unwrap().saved.is_none());
}

#[tokio::test]
async fn a_scan_that_cant_start_waits_for_another_done() {
    let scan = Uuid::new_v4();
    let issue = warning("A", &[scan]);
    let session = Session::open(vec![issue.clone()]).await;
    session.scanopy.lock().unwrap().refused = vec![ToolRoute::StartScan];
    let attempts = || {
        let scanopy = session.scanopy.lock().unwrap();
        let calls = scanopy.calls.iter();
        calls
            .filter(|route| **route == ToolRoute::StartScan)
            .count()
    };
    session.done(&issue).await;
    session
        .until("the refusal", |s| s.calls.contains(&ToolRoute::StartScan))
        .await;
    session.settle().await;
    let list = session.list().await;
    let state = &list["scans"][0]["state"];
    assert!(
        state.as_str().unwrap().starts_with("couldn't run"),
        "{state}"
    );
    assert!(!list.to_string().contains("waits for its scan"), "{list}");
    session.settle().await;
    assert_eq!(attempts(), 1, "reading the list starts nothing");

    session.scanopy.lock().unwrap().refused.clear();
    session.done(&issue).await;
    session
        .until("the scan starts", |s| !s.starts.is_empty())
        .await;
}

/// A run someone stopped says nothing about a fix, so the agent isn't told to try another cause.
#[tokio::test]
async fn a_run_that_didnt_finish_leaves_a_warning_unknown() {
    let scan = Uuid::new_v4();
    let issue = warning("A", &[scan]);
    let session = Session::open(vec![issue.clone()]).await;
    session.done(&issue).await;
    session
        .until("the scan starts", |s| !s.starts.is_empty())
        .await;
    {
        let mut scanopy = session.scanopy.lock().unwrap();
        let stopped = json!({ "phase": "Cancelled", "reason": "UserCancelled", "warnings": [] });
        scanopy.endings.push_back(stopped);
        scanopy.end(scan);
    }
    let finished = session.until_scan_is(scan, "finished").await;
    assert_eq!(finished["results"][0]["cleared"], Value::Null);
}

#[tokio::test]
async fn an_issue_too_large_to_send_hides_no_other() {
    let issues = ["A", "B", "C"].map(|code| warning(code, &[]));
    let session = Session::open(issues.to_vec()).await;
    session.scanopy.lock().unwrap().too_large = vec![1];
    let list = session.list().await;
    let shown: Vec<&Value> = list["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|issue| &issue["issue"])
        .collect();
    assert_eq!(shown, ["A", "C"]);
    assert!(list["too_large"].is_string());
    session.done(&issues[2]).await;
}

#[tokio::test]
async fn a_long_list_is_read_in_parts() {
    let issues: Vec<Value> = (0..400)
        .map(|n| warning(&format!("{n} {}", "x".repeat(200)), &[]))
        .collect();
    let session = Session::open(issues.clone()).await;
    let (mut read, mut parts) = (Vec::new(), 0);
    while read.len() < issues.len() {
        let part = session
            .call(Action::List {
                site_ids: Vec::new(),
                offset: read.len(),
            })
            .await;
        assert!(part.to_string().len() <= MAX_ANSWER_BYTES);
        let found = part["issues"].as_array().unwrap();
        assert!(!found.is_empty());
        read.extend(found.iter().map(|issue| issue["key"].clone()));
        parts += 1;
    }
    assert!(parts > 1);
    let keys: Vec<Value> = issues.iter().map(|issue| issue["key"].clone()).collect();
    assert_eq!(read, keys);
}

/// Each change is saved as JSON. The API reads it as the record it is, with the change in it.
#[tokio::test]
async fn the_api_reads_what_a_change_saves() {
    let session = Session::open(Vec::new()).await;
    let id = Uuid::new_v4();
    let load = |record: Value| session.scanopy.lock().unwrap().record = record;
    let site_id = Uuid::new_v4();
    let read_scan = |saved: Value| serde_json::from_value::<Discovery>(saved).unwrap();
    let read_settings = |saved: Value| -> ScanSettings {
        match read_scan(saved).base.discovery_type {
            DiscoveryType::Unified { scan_settings, .. } => scan_settings,
            other => panic!("{other:?}"),
        }
    };

    load(json!(Discovery::new(DiscoveryBase {
        discovery_type: DiscoveryType::Unified {
            host_id: id,
            subnet_ids: None,
            host_naming_fallback: Default::default(),
            scan_settings: Default::default(),
        },
        run_type: RunType::Scheduled {
            cron_schedule: "0 0 1 * * *".to_string(),
            last_run: None,
            enabled: true,
            timezone: None,
        },
        name: "Scan".to_string(),
        daemon_id: id,
        site_id,
        tags: Vec::new(),
    })));
    let schedule = Change::ScanSchedule {
        scan_id: id,
        cron_schedule: "0 0 2 * * *".to_string(),
    };
    let saved = read_scan(session.saved(schedule).await);
    assert!(matches!(
        saved.base.run_type,
        RunType::Scheduled { cron_schedule, .. } if cron_schedule == "0 0 2 * * *"
    ));
    let limit = Change::ScanTimeLimit {
        scan_id: id,
        minutes: 90,
    };
    let settings = read_settings(session.saved(limit).await);
    assert_eq!(settings.max_discovery_duration, Some(90 * 60));
    let cutoff = Change::ScanArpCutoff {
        scan_id: id,
        prefix: 14,
    };
    let settings = read_settings(session.saved(cutoff).await);
    assert_eq!(settings.arp_scan_cutoff, Some(14));
    let subnets = Change::ScanSubnets {
        scan_id: id,
        add: vec![site_id],
        remove: Vec::new(),
    };
    match read_scan(session.saved(subnets).await).base.discovery_type {
        DiscoveryType::Unified { subnet_ids, .. } => assert_eq!(subnet_ids, Some(vec![site_id])),
        other => panic!("{other:?}"),
    }
    for refused in [
        Change::ScanTimeLimit {
            scan_id: id,
            minutes: 0,
        },
        Change::ScanArpCutoff {
            scan_id: id,
            prefix: 33,
        },
    ] {
        let refused = session
            .proxy
            .run_fix(Some(Action::Change { change: refused }));
        assert!(refused.await.is_err());
    }

    load(json!(Credential::new(CredentialBase::default())));
    let targets = Change::CredentialTargets {
        credential_id: id,
        add_host_ids: vec![id],
        remove_host_ids: Vec::new(),
        add_site_ids: vec![site_id],
        remove_site_ids: Vec::new(),
    };
    let saved: Credential = serde_json::from_value(session.saved(targets).await).unwrap();
    assert_eq!(saved.base.assigned_site_ids, [site_id]);
    assert_eq!(saved.base.host_assignments[0].host_id, id);

    load(json!(Credential::new(CredentialBase {
        credential_type: CredentialTypeDiscriminants::SnmpCommunity.to_credential_type(),
        ..Default::default()
    })));
    let settings = Change::CredentialSettings {
        credential_id: id,
        fields: Default::default(),
        files: [(
            "community".to_string(),
            "/etc/scanopy/community".to_string(),
        )]
        .into(),
        daemon_os: None,
        login_credential_id: None,
    };
    let saved: Credential = serde_json::from_value(session.saved(settings).await).unwrap();
    assert_eq!(saved.base.daemon_os, Some(OsFamily::default()));
    assert!(matches!(
        saved.base.credential_type,
        CredentialType::SnmpCommunity { community: SecretValue::FilePath { path } }
            if path.as_str() == "/etc/scanopy/community"
    ));

    load(json!(crate::tests::subnet(&site_id)));
    let range = Change::CorrectSubnet {
        subnet_id: id,
        cidr: "10.0.4.0/22".parse().unwrap(),
    };
    let saved: Subnet = serde_json::from_value(session.saved(range).await).unwrap();
    assert_eq!(saved.base.cidr.to_string(), "10.0.4.0/22");

    let hosts = Change::DismissHosts { host_ids: vec![id] };
    let settled = session.call(Action::Change { change: hosts }).await;
    assert_eq!(settled["changed"]["dismissed_hosts"], json!([id]));
}

#[tokio::test]
async fn waking_a_daemon_leaves_a_held_scan_alone() {
    let (held, free) = (Uuid::new_v4(), Uuid::new_v4());
    let session = Session::open(vec![warning("A", &[held])]).await;
    session.scanopy.lock().unwrap().ended = [held, free]
        .map(|id| json!({ "id": id, "name": "Scan" }))
        .to_vec();
    let wake = Change::WakeDaemon {
        daemon_id: Uuid::nil(),
    };
    session.call(Action::Change { change: wake }).await;
    assert_eq!(session.starts(), [free]);
}

/// The scan `done` queued or started takes the daemon off standby too, so waking it starts no other.
#[tokio::test]
async fn waking_a_daemon_starts_no_second_run() {
    let scan = Uuid::new_v4();
    let fixed = warning("A", &[scan]);
    let session = Session::open(vec![fixed.clone()]).await;
    let earlier = (scan, Uuid::new_v4());
    {
        let mut scanopy = session.scanopy.lock().unwrap();
        scanopy.ended = vec![json!({ "id": scan, "name": "Scan" })];
        scanopy.sessions.push(earlier);
    }
    let wake = || Action::Change {
        change: Change::WakeDaemon {
            daemon_id: Uuid::nil(),
        },
    };
    session.done(&fixed).await;
    session.call(wake()).await;
    assert!(session.starts().is_empty(), "an earlier run is going");

    session.scanopy.lock().unwrap().end(scan);
    session
        .until("the scan starts", |s| !s.starts.is_empty())
        .await;
    session.call(wake()).await;
    session.settle().await;
    assert_eq!(session.starts(), [scan]);
}

/// The old key stops working at once, so nothing that can fail comes after it is replaced.
#[tokio::test]
async fn a_key_stays_when_its_replacement_cant_be_installed() {
    let session = Session::open(Vec::new()).await;
    session.scanopy.lock().unwrap().refused = vec![ToolRoute::DaemonInstallCommand];
    let replace = Change::ReplaceDaemonKey {
        daemon_id: Uuid::nil(),
        os: None,
        ssh_host: None,
        docker: false,
    };
    let refused = session
        .proxy
        .run_fix(Some(Action::Change { change: replace }));
    assert!(refused.await.is_err());
    let calls = session.scanopy.lock().unwrap().calls.clone();
    assert!(!calls.contains(&ToolRoute::RotateDaemonKey), "{calls:?}");
}
