//! When a scan starts, and what its run says about the Issues that waited for it.
//!
//! A scan starts once every open Issue it clears is done or set aside, so several fixes share one
//! run. An Issue is judged by the run of its own scan: the Issues list keeps the warnings of a
//! daemon's latest finished run only, so another scan's run can hide them.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::anyhow;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ListedIssue, open_issues, uuid};
use crate::daemon::discovery::types::base::{DiscoveryPhase, DiscoveryTerminalReason};
use crate::installer::mcp::connection::Server;
use crate::server::issues::types::IssueKeyDiscriminants;
use crate::server::mcp::tool_routes::ToolRoute;

#[cfg(not(test))]
const POLL: Duration = Duration::from_secs(10);
#[cfg(test)]
const POLL: Duration = Duration::from_millis(20);

/// Failed reads in a row before a scan is given up on: five minutes.
const MAX_FAILED_READS: u32 = 30;
/// Runs in a row a busy daemon may turn away.
const MAX_BUSY_RUNS: u32 = 5;

/// What this session did about the open Issues. It ends with the process.
#[derive(Clone, Default)]
pub struct Fixes(Arc<Mutex<Record>>);

#[derive(Default)]
struct Record {
    /// Fixed Issues by the scan that will show it: an Issue two scans clear is here twice.
    done: Vec<(Uuid, Value)>,
    /// Fixed Issues no scan clears.
    done_without_scan: Vec<Value>,
    set_aside: Vec<(Value, String)>,
    scans: BTreeMap<Uuid, Scan>,
}

/// A scan this session starts, or has started.
#[derive(Default)]
struct Scan {
    /// `None` until its Issues are handled.
    state: Option<State>,
    /// What its runs said about each Issue, the latest run that judged it.
    results: Vec<Verdict>,
}

impl Scan {
    fn add_results(&mut self, new: Vec<Verdict>) {
        self.results
            .retain(|old| new.iter().all(|verdict| verdict.key != old.key));
        self.results.extend(new);
    }
}

#[derive(PartialEq)]
enum State {
    /// Ready to run. It starts once no earlier run of it is going and its daemon takes it.
    Queued,
    /// Its run was started after the fixes. Holds the fixed Issues' keys.
    Running(Vec<Value>),
    Finished,
    /// It starts again when another of its fixes is marked done.
    CouldNotRun(String),
}

#[derive(Clone)]
struct Verdict {
    key: Value,
    /// `None` when the run can't tell.
    cleared: Option<bool>,
    why: String,
}

impl Record {
    fn is_done(&self, key: &Value, scan_id: Uuid) -> bool {
        self.done
            .iter()
            .any(|(scan, done)| *scan == scan_id && done == key)
    }

    fn set_aside_for(&self, key: &Value) -> Option<&str> {
        let mut found = self.set_aside.iter().filter(|(aside, _)| aside == key);
        found.next().map(|(_, reason)| reason.as_str())
    }

    /// The open Issues `scan_id` clears that are neither done, set aside nor checked by its run now.
    fn unhandled<'a>(&self, scan_id: Uuid, open: &'a [ListedIssue]) -> Vec<&'a ListedIssue> {
        let checked_now = match self.scans.get(&scan_id).and_then(|s| s.state.as_ref()) {
            Some(State::Running(keys)) => keys.as_slice(),
            _ => &[],
        };
        open.iter()
            .filter(|issue| issue.scans().contains(&scan_id))
            .filter(|issue| !checked_now.contains(issue.key()))
            .filter(|issue| {
                !self.is_done(issue.key(), scan_id) && self.set_aside_for(issue.key()).is_none()
            })
            .collect()
    }

    fn is_ready(&self, scan_id: Uuid, open: &[ListedIssue]) -> bool {
        self.done.iter().any(|(scan, _)| *scan == scan_id)
            && self.unhandled(scan_id, open).is_empty()
    }

    fn is_under_way(&self, scan_id: Uuid) -> bool {
        self.scans
            .get(&scan_id)
            .is_some_and(|scan| matches!(scan.state, Some(State::Queued | State::Running(_))))
    }

    fn could_not_run(&self, scan_id: Uuid) -> bool {
        self.scans
            .get(&scan_id)
            .is_some_and(|scan| matches!(scan.state, Some(State::CouldNotRun(_))))
    }

    fn set_state(&mut self, scan_id: Uuid, state: Option<State>) {
        self.scans.entry(scan_id).or_default().state = state;
    }
}

impl Fixes {
    fn lock(&self) -> MutexGuard<'_, Record> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn mark_done(&self, issue: &ListedIssue) {
        let mut record = self.lock();
        let key = issue.key();
        record.set_aside.retain(|(aside, _)| aside != key);
        let scans = issue.scans();
        if scans.is_empty() && !record.done_without_scan.contains(key) {
            record.done_without_scan.push(key.clone());
        }
        for scan_id in scans {
            if !record.is_done(key, scan_id) {
                record.done.push((scan_id, key.clone()));
            }
            if record.could_not_run(scan_id) {
                record.set_state(scan_id, None);
            }
        }
    }

    pub(super) fn set_aside(&self, issue: &ListedIssue, reason: &str) {
        let mut record = self.lock();
        let key = issue.key();
        record.done.retain(|(_, done)| done != key);
        record.done_without_scan.retain(|done| done != key);
        record.set_aside.retain(|(aside, _)| aside != key);
        record.set_aside.push((key.clone(), reason.to_string()));
    }

    /// Whether no Issue has been recorded as done or set aside yet.
    pub(super) fn is_empty(&self) -> bool {
        let record = self.lock();
        record.scans.is_empty()
            && record.done.is_empty()
            && record.done_without_scan.is_empty()
            && record.set_aside.is_empty()
    }

    /// Whether this session has queued or started `scan_id` and it hasn't finished.
    pub(super) fn is_under_way(&self, scan_id: Uuid) -> bool {
        self.lock().is_under_way(scan_id)
    }

    /// The open Issues `scan_id` clears that nobody has handled yet, by title.
    pub(super) fn waiting_for(&self, scan_id: Uuid, open: &[ListedIssue]) -> Vec<String> {
        let record = self.lock();
        let unhandled = record.unhandled(scan_id, open).into_iter();
        unhandled.map(|issue| issue.title().to_string()).collect()
    }

    /// Starts every scan whose Issues are all handled.
    pub(super) fn start_ready(&self, server: &Arc<Server>, open: &[ListedIssue]) {
        let mut record = self.lock();
        let mut scan_ids: Vec<Uuid> = record.done.iter().map(|(scan, _)| *scan).collect();
        scan_ids.sort();
        scan_ids.dedup();
        for scan_id in scan_ids {
            if record.is_under_way(scan_id)
                || record.could_not_run(scan_id)
                || !record.is_ready(scan_id, open)
            {
                continue;
            }
            record.set_state(scan_id, Some(State::Queued));
            let (fixes, server) = (self.clone(), server.clone());
            tokio::spawn(async move {
                if let Err(e) = fixes.run(&server, scan_id).await {
                    let mut record = fixes.lock();
                    // The fixes still wait for a run.
                    let state = record.scans.get_mut(&scan_id).and_then(|s| s.state.take());
                    if let Some(State::Running(keys)) = state {
                        let keys = keys.into_iter().map(|key| (scan_id, key));
                        record.done.extend(keys);
                    }
                    record.set_state(scan_id, Some(State::CouldNotRun(format!("{e:#}"))));
                }
            });
        }
    }

    /// Runs `scan_id` until every fix made for it has been judged by a run that started after it.
    async fn run(&self, server: &Server, scan_id: Uuid) -> anyhow::Result<()> {
        let mut busy_runs = 0;
        loop {
            let is_this_scan = |session: &Value| uuid(&session["discovery_id"]) == Some(scan_id);
            wait_until_ended(server, is_this_scan).await?;
            // Issues found since the last fix hold the scan too.
            let open = open_issues(server, &[]).await?.issues;
            let fixed: Vec<Value> = {
                let mut record = self.lock();
                if !record.is_ready(scan_id, &open) {
                    record.set_state(scan_id, None);
                    return Ok(());
                }
                let (now, later) = std::mem::take(&mut record.done)
                    .into_iter()
                    .partition(|(scan, _)| *scan == scan_id);
                record.done = later;
                let now: Vec<(Uuid, Value)> = now;
                let keys: Vec<Value> = now.into_iter().map(|(_, key)| key).collect();
                record.set_state(scan_id, Some(State::Running(keys.clone())));
                keys
            };

            let started: Value = server
                .api(ToolRoute::StartScan, None, &[], Some(&json!(scan_id)))
                .await?;
            let session = uuid(&started["session_id"])
                .ok_or_else(|| anyhow!("Scanopy didn't name the run it started"))?;
            wait_until_ended(server, |s| uuid(&s["session_id"]) == Some(session)).await?;
            let run = finished_run(server, &started["daemon_id"], session).await?;

            let is_busy = run["reason"] == json!(DiscoveryTerminalReason::DaemonBusy);
            busy_runs = if is_busy { busy_runs + 1 } else { 0 };
            let mut record = self.lock();
            if is_busy && busy_runs < MAX_BUSY_RUNS {
                // The daemon turned the run away, which says nothing about the fixes.
                let fixed = fixed.into_iter().map(|key| (scan_id, key));
                record.done.extend(fixed);
                record.set_state(scan_id, Some(State::Queued));
                continue;
            }
            let results = fixed.into_iter().map(|key| judge(key, &run)).collect();
            // A fix made while this ran waits for a run of its own.
            let is_ready = record.done.iter().any(|(scan, _)| *scan == scan_id);
            let state = if is_ready {
                State::Queued
            } else {
                State::Finished
            };
            let scan = record.scans.entry(scan_id).or_default();
            scan.state = Some(state);
            scan.add_results(results);
            if !is_ready {
                return Ok(());
            }
        }
    }

    /// Where an open Issue stands in this session.
    pub(super) fn status(&self, issue: &ListedIssue) -> String {
        let record = self.lock();
        let key = issue.key();
        if let Some(reason) = record.set_aside_for(key) {
            return format!("set aside: {reason}");
        }
        let scans = issue.scans();
        let in_run = |scan_id: &Uuid| {
            record.scans.get(scan_id).is_some_and(
                |scan| matches!(&scan.state, Some(State::Running(keys)) if keys.contains(key)),
            )
        };
        if scans.iter().any(in_run) {
            return "done, and its scan is running".to_string();
        }
        if scans
            .iter()
            .any(|scan_id| record.is_done(key, *scan_id) && record.could_not_run(*scan_id))
        {
            return "done, but its scan couldn't run. Fix what the scan's state names, then pass the Issue in done again".to_string();
        }
        if scans.iter().any(|scan_id| record.is_done(key, *scan_id)) {
            return "done, and waits for its scan".to_string();
        }
        if record.done_without_scan.contains(key) {
            return "done, but still open. No known scan clears it: read it again after the daemon's next scan or contact".to_string();
        }
        let verdicts: Vec<&Verdict> = scans
            .iter()
            .filter_map(|scan_id| record.scans.get(scan_id))
            .flat_map(|scan| &scan.results)
            .filter(|verdict| verdict.key == *key)
            .collect();
        let with = |cleared| verdicts.iter().find(|verdict| verdict.cleared == cleared);
        if let Some(verdict) = with(Some(false)) {
            return format!("not cleared: {}", verdict.why);
        }
        match with(None) {
            Some(verdict) => format!(
                "not known: {}. Pass it in done again to run its scan once more",
                verdict.why
            ),
            None => "open".to_string(),
        }
    }

    /// Each scan the fixes wait for: what holds it, or what its run cleared.
    pub(super) fn describe(&self, open: &[ListedIssue]) -> Vec<Value> {
        let record = self.lock();
        let mut scan_ids: Vec<Uuid> = open.iter().flat_map(ListedIssue::scans).collect();
        scan_ids.extend(record.scans.keys());
        scan_ids.sort();
        scan_ids.dedup();
        let title = |key: &Value| {
            let issue = open.iter().find(|issue| issue.key() == key);
            issue.map(|issue| issue.title().to_string())
        };
        scan_ids
            .into_iter()
            .map(|scan_id| {
                let scan = record.scans.get(&scan_id);
                let mut described = json!({ "scan_id": scan_id });
                described["state"] = json!(match scan.and_then(|scan| scan.state.as_ref()) {
                    Some(State::Queued) =>
                        "queued, starts when no earlier run of it is going and its daemon is free"
                            .to_string(),
                    Some(State::Running(_)) => "running".to_string(),
                    Some(State::Finished) => "finished".to_string(),
                    Some(State::CouldNotRun(why)) => format!("couldn't run: {why}"),
                    None => "not started".to_string(),
                });
                let waits_for: Vec<&str> = record
                    .unhandled(scan_id, open)
                    .into_iter()
                    .map(ListedIssue::title)
                    .collect();
                if !waits_for.is_empty() {
                    described["waits_for"] = json!(waits_for);
                }
                let results = scan.map(|scan| scan.results.as_slice()).unwrap_or_default();
                if !results.is_empty() {
                    described["results"] = results
                        .iter()
                        .map(|verdict| {
                            json!({
                                "key": verdict.key,
                                "issue": title(&verdict.key),
                                "cleared": verdict.cleared,
                                "why": verdict.why,
                            })
                        })
                        .collect();
                }
                described
            })
            .collect()
    }
}

/// What a finished run says about the Issue `key` names.
fn judge(key: Value, run: &Value) -> Verdict {
    let is_complete = run["phase"] == json!(DiscoveryPhase::Complete);
    let is_type = |r#type: IssueKeyDiscriminants| key["type"] == r#type.as_ref();
    let ended = || {
        let text = |field: &str| run[field].as_str().unwrap_or_default().to_string();
        format!(
            "the run didn't finish: {} {}",
            text("reason"),
            text("error")
        )
        .trim_end()
        .to_string()
    };
    let (cleared, why) = if is_type(IssueKeyDiscriminants::RunWarning) {
        let mut warnings = run["warnings"].as_array().into_iter().flatten();
        if !is_complete {
            (None, ended())
        } else if warnings.any(|warning| warning["code"] == key["code"]) {
            (Some(false), "the new run still reports it".to_string())
        } else {
            (Some(true), "the new run no longer reports it".to_string())
        }
    } else if is_type(IssueKeyDiscriminants::FailedScans) {
        if is_complete {
            (Some(true), "the scan finished".to_string())
        } else if run["reason"] != key["reason"] && is_interrupted(run) {
            (None, ended())
        } else {
            (Some(false), ended())
        }
    } else {
        (None, "read the open Issues again".to_string())
    };
    Verdict { key, cleared, why }
}

/// Whether something other than the scan ended the run, so it says nothing about a fix.
fn is_interrupted(run: &Value) -> bool {
    let reason = serde_json::from_value(run["reason"].clone());
    reason.is_ok_and(|reason: DiscoveryTerminalReason| {
        reason == DiscoveryTerminalReason::UserCancelled || reason.clears_on_next_run()
    })
}

/// Waits until no session `is_awaited` matches is left on the server.
async fn wait_until_ended(
    server: &Server,
    is_awaited: impl Fn(&Value) -> bool,
) -> anyhow::Result<()> {
    let mut failed_reads = 0;
    loop {
        let sessions = server
            .api::<Vec<Value>>(ToolRoute::RunningScans, None, &[], None)
            .await;
        match sessions {
            Ok(sessions) if !sessions.iter().any(&is_awaited) => return Ok(()),
            Ok(_) => failed_reads = 0,
            Err(e) if failed_reads >= MAX_FAILED_READS => return Err(e),
            Err(_) => failed_reads += 1,
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The record of a session that ended. The server writes it just after the session goes.
async fn finished_run(server: &Server, daemon_id: &Value, session: Uuid) -> anyhow::Result<Value> {
    let query = [
        (
            "daemon_ids",
            daemon_id.as_str().unwrap_or_default().to_string(),
        ),
        ("historical", "true".to_string()),
        ("order_by", "created_at".to_string()),
        ("order_direction", "desc".to_string()),
        ("limit", "50".to_string()),
    ];
    let mut failure = None;
    for _ in 0..MAX_FAILED_READS {
        let runs = server
            .api::<Vec<Value>>(ToolRoute::Scans, None, &query, None)
            .await;
        match runs {
            Ok(runs) => {
                let found = runs.into_iter().find_map(|mut run| {
                    let results = run["run_type"]["results"].take();
                    (uuid(&results["session_id"]) == Some(session)).then_some(results)
                });
                if let Some(run) = found {
                    return Ok(run);
                }
                failure = None;
            }
            Err(e) => failure = Some(e),
        }
        tokio::time::sleep(POLL).await;
    }
    Err(failure.unwrap_or_else(|| anyhow!("Scanopy has no record of the run")))
}
