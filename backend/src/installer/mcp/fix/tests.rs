//! The fix tool against a Scanopy that runs scans on demand.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::{Method, Uri};
use serde_json::{Value, json};
use strum::IntoEnumIterator;
use uuid::Uuid;

use super::{FixIssuesArgs, SetAside, change::Change};
use crate::installer::mcp::connection::{Connection, Server};
use crate::installer::mcp::proxy::Proxy;
use crate::server::mcp::tool_routes::ToolRoute;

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
        let app = Router::new().fallback(move |method: Method, uri: Uri, body: String| async move {
            let body: Value = serde_json::from_str(&body).unwrap_or_default();
            let mut scanopy = state.lock().unwrap();
            if uri.path() == "/mcp" {
                let text = json!({ "total": scanopy.issues.len(), "issues": scanopy.issues, "checks": {} });
                let content = json!([{ "type": "text", "text": text.to_string() }]);
                return json!({ "result": { "content": content } }).to_string();
            }
            let id = uri.path().split('/').find_map(|part| part.parse().ok());
            let route = ToolRoute::iter()
                .find(|route| route.method() == method && route.path(id) == uri.path())
                .unwrap();
            json!({ "data": scanopy.answer(route, body) }).to_string()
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

    async fn call(&self, args: FixIssuesArgs) -> Value {
        self.proxy.run_fix(args).await.unwrap()
    }

    async fn done(&self, issue: &Value) -> Value {
        self.call(FixIssuesArgs {
            done: vec![issue["key"].clone()],
            ..no_args()
        })
        .await
    }

    async fn list(&self) -> Value {
        self.call(no_args()).await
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

fn no_args() -> FixIssuesArgs {
    serde_json::from_value(json!({})).unwrap()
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
    let aside = SetAside {
        key: issues[1]["key"].clone(),
        reason: "needs new hardware".to_string(),
    };
    session
        .call(FixIssuesArgs {
            set_aside: Some(aside),
            ..no_args()
        })
        .await;
    session.settle().await;
    assert!(session.starts().is_empty());

    session.done(&issues[2]).await;
    session
        .until("the scan starts", |s| !s.starts.is_empty())
        .await;
    // Reading and marking again while it runs starts nothing.
    session.list().await;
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
    session.until_scan_is(scan, "finished").await;
    assert_eq!(session.starts().len(), 2);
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
    let saved = async |change: Change| {
        let args = FixIssuesArgs {
            change: Some(change),
            ..no_args()
        };
        session.call(args).await;
        session.scanopy.lock().unwrap().saved.take().unwrap()
    };
    let mut expected = record.clone();
    expected["discovery_type"]["scan_settings"]["arp_scan_cutoff"] = json!(14);
    let cutoff = Change::ScanArpCutoff {
        scan_id: id,
        prefix: 14,
    };
    assert_eq!(saved(cutoff).await, expected);

    let mut expected = record;
    expected["discovery_type"]["subnet_ids"] = Value::Null;
    let without = Change::ScanSubnets {
        scan_id: id,
        add: Vec::new(),
        remove: vec![id],
    };
    assert_eq!(saved(without).await, expected);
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
    session
        .call(FixIssuesArgs {
            change: Some(change),
            ..no_args()
        })
        .await;
    let saved = session.scanopy.lock().unwrap().saved.take().unwrap();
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
    let args = FixIssuesArgs {
        change: Some(change),
        ..no_args()
    };
    assert!(session.proxy.run_fix(args).await.is_err());
    assert!(session.scanopy.lock().unwrap().saved.is_none());
}
