//! The session state machine, as synchronous functions over the in-memory maps.
//!
//! `DiscoveryService` keeps session state in five maps behind separate `RwLock`s. Every
//! transition here runs with the guards already held, so the steps a transition depends on (a
//! promotion that is only correct because the finished session was just removed from the same
//! queue, a stamp the stall sweep reads next tick) happen inside one synchronous call that no
//! `.await` can split. The async work a transition triggers (storage writes, event publishes) comes
//! back as data for the caller to run after the guards drop, which is what keeps a slow subscriber
//! from holding the locks every reader waits on.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::daemon::discovery::types::base::{DiscoveryPhase, DiscoveryTerminalReason};
use crate::server::daemons::r#impl::api::DiscoveryUpdatePayload;
use crate::server::discovery::r#impl::types::DiscoveryType;

/// How long a daemon has to end a session after a cancel is requested. Past it, the server ends
/// the session itself (see [`end_overdue_cancels`]). A current daemon aborts a session that ignores
/// its cancel token after 30s, so this is reached only by a daemon that predates that, or one that
/// took the cancel and kept running anyway.
pub(crate) const CANCEL_DEADLINE: Duration = Duration::minutes(2);

/// A cancel requested for the session a daemon is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PendingCancel {
    pub session_id: Uuid,
    pub requested_at: DateTime<Utc>,
}

/// The five session maps, borrowed from guards the caller holds.
pub(crate) struct SessionMaps<'a> {
    pub sessions: &'a mut HashMap<Uuid, DiscoveryUpdatePayload>,
    pub last_updated: &'a mut HashMap<Uuid, DateTime<Utc>>,
    pub daemon_sessions: &'a mut HashMap<Uuid, Vec<Uuid>>,
    pub discovery_sessions: &'a mut HashMap<Uuid, Uuid>,
    /// daemon_id → the cancel requested for the session it is running.
    pub pull_cancellations: &'a mut HashMap<Uuid, PendingCancel>,
}

/// What applying one daemon update did to the maps.
pub(crate) enum UpdateOutcome {
    /// A repeat of a terminal update already processed: nothing changed but the stamp.
    Ignored,
    /// The session is recorded and still running.
    Progress,
    /// The session reached a terminal phase and has left the maps.
    Terminal(Box<TerminalEffects>),
}

/// Everything the post-lock work of a finished session needs, captured while the maps still held it.
pub(crate) struct TerminalEffects {
    /// The session as recorded once the update was applied.
    pub session: DiscoveryUpdatePayload,
    /// The discovery configuration the session ran for. Read here because the mapping it comes from
    /// is cleared once the session's post-lock work is done.
    pub parent_discovery_id: Option<Uuid>,
    /// The queued session promoted to `Pending` in its place, if any.
    pub promoted: Option<PromotedSession>,
}

/// A queued session moved to the front of its daemon's queue.
pub(crate) struct PromotedSession {
    pub session_id: Uuid,
    pub discovery_type: DiscoveryType,
    pub discovery_id: Option<Uuid>,
}

/// Apply a daemon's update to the maps.
///
/// A session the server has never seen is created from the update, which is how a session
/// survives a server restart. An update for a session that has already finished and left the maps
/// is ignored: a terminal one is a redundant re-delivery (old daemons repeat their terminal
/// payload), and a non-terminal one comes from a daemon still running a session the server already
/// ended, typically a reaped stall, which must not come back without the discovery it ran for.
/// Either way the stamp in `last_updated` is refreshed first, so a daemon that keeps talking keeps
/// its session's tombstone alive.
///
/// On a terminal update the session leaves `sessions` and its daemon's queue, the daemon's pending
/// pull cancellation is dropped (a cancel for a session that already ended must not land on the
/// next one), and a `Queued` session at the head of the queue is promoted. The session is recorded
/// with the reason it ended. Its `discovery_sessions` entry is left for the caller to remove.
pub(crate) fn apply_update(
    maps: &mut SessionMaps,
    update: &DiscoveryUpdatePayload,
    now: DateTime<Utc>,
) -> UpdateOutcome {
    apply(maps, update, now, Origin::Daemon)
}

/// Apply an update the server decided on itself, such as failing a session whose daemon
/// restarted. It differs from a daemon's update in two ways: its reason is kept as given, and it
/// never creates a session, because the server can only end one it is tracking.
pub(crate) fn apply_server_update(
    maps: &mut SessionMaps,
    update: &DiscoveryUpdatePayload,
    now: DateTime<Utc>,
) -> UpdateOutcome {
    apply(maps, update, now, Origin::Server)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Daemon,
    Server,
}

fn apply(
    maps: &mut SessionMaps,
    update: &DiscoveryUpdatePayload,
    now: DateTime<Utc>,
    origin: Origin,
) -> UpdateOutcome {
    let session_id = update.session_id;
    let last_heard = maps.last_updated.get(&session_id).copied();
    let already_seen = last_heard.is_some();
    maps.last_updated.insert(session_id, now);

    if !maps.sessions.contains_key(&session_id) {
        if already_seen || origin == Origin::Server {
            tracing::debug!(
                session_id = %session_id,
                phase = %update.phase,
                "Ignoring update for a session that has already finished"
            );
            return UpdateOutcome::Ignored;
        }

        tracing::info!(
            session_id = %session_id,
            daemon_id = %update.daemon_id,
            site_id = %update.site_id,
            "Auto-creating session from daemon update"
        );
        maps.daemon_sessions
            .entry(update.daemon_id)
            .or_default()
            .push(session_id);
        if let Some(discovery_id) = update.discovery_id {
            maps.discovery_sessions.insert(discovery_id, session_id);
        }
        maps.sessions.insert(session_id, update.clone());
    }

    let Some(session) = maps.sessions.get_mut(&session_id) else {
        unreachable!("the session was present or inserted above");
    };
    // An update that does not say when the scan last advanced leaves what an earlier one said.
    let last_activity_at = update.last_activity_at.or(session.last_activity_at);
    *session = update.clone();
    session.last_activity_at = last_activity_at;
    // A client that opens the stream mid-run times the session's silence from this, not from
    // when it happened to connect. A server-ended session was last heard from before this update.
    session.last_update_at = match origin {
        Origin::Daemon => Some(now),
        Origin::Server => last_heard,
    };

    if !session.phase.is_terminal() {
        return UpdateOutcome::Progress;
    }

    if origin == Origin::Daemon {
        session.reason = reason_for_daemon_terminal(session.phase, update.reason);
    }
    let session = session.clone();
    let parent_discovery_id = maps
        .discovery_sessions
        .iter()
        .find(|(_, sid)| **sid == session_id)
        .map(|(did, _)| *did);
    // A daemon that reported the end has stopped. A session the server ended can still be running
    // on its daemon, and its cancel is how that daemon learns to stop, as for a reaped session: it
    // stays, and is sent once (see `cancellation_to_deliver`).
    if origin == Origin::Daemon {
        maps.pull_cancellations.remove(&session.daemon_id);
    }
    let promoted = remove_from_queue_and_promote_head(maps, session.daemon_id, session_id, now);
    maps.sessions.remove(&session_id);

    UpdateOutcome::Terminal(Box::new(TerminalEffects {
        session,
        parent_discovery_id,
        promoted,
    }))
}

/// The reason a daemon-reported terminal phase is recorded with.
///
/// A daemon's own reason is kept only when it is one only a daemon can know; the server assigns
/// every other from the phase. A daemon reporting `Cancelled` is reporting a user's cancel: a
/// session the stall sweep cancelled has already left the maps, so its daemon's report is ignored.
fn reason_for_daemon_terminal(
    phase: DiscoveryPhase,
    sent: Option<DiscoveryTerminalReason>,
) -> Option<DiscoveryTerminalReason> {
    match phase {
        DiscoveryPhase::Complete => Some(DiscoveryTerminalReason::Completed),
        DiscoveryPhase::Cancelled => Some(DiscoveryTerminalReason::UserCancelled),
        DiscoveryPhase::Failed => Some(
            sent.filter(|reason| reason.daemon_assigned())
                .unwrap_or(DiscoveryTerminalReason::DaemonReportedFailure),
        ),
        _ => None,
    }
}

/// Remove a finished session from its daemon's queue and, if the session now at the head is
/// waiting in `Queued`, promote it to `Pending`, stamping it so the stall sweep times it from its
/// promotion rather than from when it was queued.
///
/// Only `Queued` is promoted. An `AwaitingSnapshot` head must wait for its site's snapshot to
/// finish; `release_site_for_snapshot` makes that decision.
fn remove_from_queue_and_promote_head(
    maps: &mut SessionMaps,
    daemon_id: Uuid,
    finished_session_id: Uuid,
    now: DateTime<Utc>,
) -> Option<PromotedSession> {
    let queue = maps.daemon_sessions.get_mut(&daemon_id)?;
    queue.retain(|id| *id != finished_session_id);

    let next = queue
        .first()
        .and_then(|next_id| maps.sessions.get_mut(next_id))
        .filter(|next| next.phase == DiscoveryPhase::Queued)?;
    next.phase = DiscoveryPhase::Pending;
    maps.last_updated.insert(next.session_id, now);

    Some(PromotedSession {
        session_id: next.session_id,
        discovery_type: next.discovery_type.clone(),
        discovery_id: next.discovery_id,
    })
}

/// Drop a session cancelled before any daemon had it (`Queued`, `Pending` or `AwaitingSnapshot`),
/// promoting the next session on the same terms as a finished one. Its stamp, if it had one, stays
/// as a tombstone.
pub(crate) fn cancel_undispatched(
    maps: &mut SessionMaps,
    session_id: Uuid,
    now: DateTime<Utc>,
) -> Option<PromotedSession> {
    let session = maps.sessions.remove(&session_id)?;
    maps.discovery_sessions.retain(|_, sid| *sid != session_id);
    maps.pull_cancellations
        .retain(|_, cancel| cancel.session_id != session_id);
    remove_from_queue_and_promote_head(maps, session.daemon_id, session_id, now)
}

/// Record a cancel for the session `daemon_id` is running. A repeat request for the same session
/// keeps the first request's time, so asking again does not push back [`CANCEL_DEADLINE`].
pub(crate) fn request_cancel(
    pull_cancellations: &mut HashMap<Uuid, PendingCancel>,
    daemon_id: Uuid,
    session_id: Uuid,
    now: DateTime<Utc>,
) {
    match pull_cancellations.get(&daemon_id) {
        Some(pending) if pending.session_id == session_id => {}
        _ => {
            pull_cancellations.insert(
                daemon_id,
                PendingCancel {
                    session_id,
                    requested_at: now,
                },
            );
        }
    }
}

/// The session a polling daemon is told to cancel, if any.
///
/// A cancel for a session still running is sent on every poll, so one lost response, or a daemon
/// that misses it, does not lose the cancel; it stops when the session ends and leaves the maps.
/// A daemon that predates the session id reads only "cancel the current session", which is safe
/// to repeat only while that session is the one it runs. The one cancel that outlives its session
/// is the stall sweep's for a session it reaped, which is the only way a daemon still running that
/// session learns to stop; it is sent once.
pub(crate) fn cancellation_to_deliver(
    sessions: &HashMap<Uuid, DiscoveryUpdatePayload>,
    pull_cancellations: &mut HashMap<Uuid, PendingCancel>,
    daemon_id: Uuid,
) -> Option<Uuid> {
    let pending = *pull_cancellations.get(&daemon_id)?;
    let running = sessions
        .get(&pending.session_id)
        .is_some_and(|session| !session.phase.is_terminal());
    if !running {
        pull_cancellations.remove(&daemon_id);
    }
    Some(pending.session_id)
}

/// End, as cancelled by the user, every running session whose cancel was requested at least
/// `deadline` ago and that its daemon has not ended. Each leaves the maps as any finished session
/// does: its stamp stays as a tombstone, so the daemon's later updates for it are ignored, and a
/// `Queued` session behind it is promoted. Its cancel is sent once more, so a daemon that was
/// frozen through the deadline stops the session when it next polls instead of resuming it.
pub(crate) fn end_overdue_cancels(
    maps: &mut SessionMaps,
    now: DateTime<Utc>,
    deadline: Duration,
) -> Vec<TerminalEffects> {
    let overdue: Vec<DiscoveryUpdatePayload> = maps
        .pull_cancellations
        .values()
        .filter(|pending| now.signed_duration_since(pending.requested_at) >= deadline)
        .filter_map(|pending| maps.sessions.get(&pending.session_id))
        .filter(|session| !session.phase.is_terminal())
        .cloned()
        .collect();

    overdue
        .into_iter()
        .filter_map(|mut session| {
            session.phase = DiscoveryPhase::Cancelled;
            session.finished_at = Some(now);
            session.reason = Some(DiscoveryTerminalReason::UserCancelled);
            session.error = Some(format!(
                "The daemon did not stop the session within {} minutes of the cancel, so the \
                 server ended it",
                deadline.num_minutes()
            ));
            match apply_server_update(maps, &session, now) {
                UpdateOutcome::Terminal(effects) => Some(*effects),
                UpdateOutcome::Ignored | UpdateOutcome::Progress => None,
            }
        })
        .collect()
}

/// Whether `daemon_id` has a session it has been handed and not finished. `Queued` and `Pending`
/// have not been dispatched, so a daemon with only those is free for the next one.
pub(crate) fn daemon_has_dispatched_session(
    sessions: &HashMap<Uuid, DiscoveryUpdatePayload>,
    daemon_sessions: &HashMap<Uuid, Vec<Uuid>>,
    daemon_id: Uuid,
) -> bool {
    !dispatched_sessions_for_daemon(sessions, daemon_sessions, daemon_id).is_empty()
}

/// The sessions queued for `daemon_id` and not finished, in queue order, dispatched or not.
fn unfinished_sessions_for_daemon<'a>(
    sessions: &'a HashMap<Uuid, DiscoveryUpdatePayload>,
    daemon_sessions: &'a HashMap<Uuid, Vec<Uuid>>,
    daemon_id: Uuid,
) -> impl Iterator<Item = &'a DiscoveryUpdatePayload> {
    daemon_sessions
        .get(&daemon_id)
        .into_iter()
        .flatten()
        .filter_map(|session_id| sessions.get(session_id))
        .filter(|s| !s.phase.is_terminal())
}

/// The sessions `daemon_id` has been handed and not finished, in queue order.
pub(crate) fn dispatched_sessions_for_daemon(
    sessions: &HashMap<Uuid, DiscoveryUpdatePayload>,
    daemon_sessions: &HashMap<Uuid, Vec<Uuid>>,
    daemon_id: Uuid,
) -> Vec<Uuid> {
    unfinished_sessions_for_daemon(sessions, daemon_sessions, daemon_id)
        .filter(|s| s.phase != DiscoveryPhase::Queued && s.phase != DiscoveryPhase::Pending)
        .map(|s| s.session_id)
        .collect()
}

/// Whether `daemon_id` runs a session the user can still cancel and hasn't: one it was handed,
/// shown in the live session list, with no cancel requested. A session the list doesn't show (an
/// interface refresh) can't be cancelled by the user, so it never counts.
pub(crate) fn daemon_has_uncancelled_session(
    sessions: &HashMap<Uuid, DiscoveryUpdatePayload>,
    daemon_sessions: &HashMap<Uuid, Vec<Uuid>>,
    pull_cancellations: &HashMap<Uuid, PendingCancel>,
    daemon_id: Uuid,
) -> bool {
    let cancelled = pull_cancellations.get(&daemon_id).map(|c| c.session_id);
    unfinished_sessions_for_daemon(sessions, daemon_sessions, daemon_id).any(|s| {
        s.phase != DiscoveryPhase::Queued
            && s.phase != DiscoveryPhase::Pending
            && s.discovery_type.records_history()
            && Some(s.session_id) != cancelled
    })
}

/// Every unfinished session of `daemon_id`, last in the queue first. Reaping them in this order
/// promotes none of them: the head is reaped last, with nothing queued behind it.
pub(crate) fn sessions_to_end_for_daemon(
    sessions: &HashMap<Uuid, DiscoveryUpdatePayload>,
    daemon_sessions: &HashMap<Uuid, Vec<Uuid>>,
    daemon_id: Uuid,
) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = unfinished_sessions_for_daemon(sessions, daemon_sessions, daemon_id)
        .map(|s| s.session_id)
        .collect();
    ids.reverse();
    ids
}

/// The daemon's `Pending` sessions, in queue order: what its next work request dispatches from.
pub(crate) fn pending_sessions_for_daemon(
    sessions: &HashMap<Uuid, DiscoveryUpdatePayload>,
    daemon_sessions: &HashMap<Uuid, Vec<Uuid>>,
    daemon_id: Uuid,
) -> Vec<DiscoveryUpdatePayload> {
    daemon_sessions
        .get(&daemon_id)
        .into_iter()
        .flatten()
        .filter_map(|session_id| sessions.get(session_id))
        .filter(|session| session.phase == DiscoveryPhase::Pending)
        .cloned()
        .collect()
}

/// Sessions the daemon has gone quiet on for longer than `threshold`.
///
/// Only phases where a daemon is expected to be making progress qualify (see
/// [`DiscoveryPhase::can_be_cleaned_up`]). `Queued` and `AwaitingSnapshot` are never stamped while
/// they wait, so admitting them would reap every one on the first sweep.
pub(crate) fn select_stalled(
    sessions: &HashMap<Uuid, DiscoveryUpdatePayload>,
    last_updated: &HashMap<Uuid, DateTime<Utc>>,
    now: DateTime<Utc>,
    threshold: Duration,
) -> Vec<DiscoveryUpdatePayload> {
    sessions
        .iter()
        .filter(|(_, session)| session.phase.can_be_cleaned_up())
        .filter(|(session_id, session)| {
            if let Some(last_update) = last_updated.get(*session_id) {
                now.signed_duration_since(*last_update) > threshold
            } else if let Some(started_at) = session.started_at {
                now.signed_duration_since(started_at) > threshold
            } else {
                // Dispatched but never reported back: its discovery_failed carries no
                // `last_update_at`, which says so.
                true
            }
        })
        .map(|(_, session)| session.clone())
        .collect()
}

/// Why a session went quiet, from when its daemon last checked in with the server.
///
/// A daemon checks in on every DaemonPoll work request and every ServerPoll status poll, at
/// intervals well under the stall threshold. One seen within the threshold is alive and has gone
/// quiet on this session alone; one not seen in that long has gone quiet altogether. With no
/// check-in on record (the daemon is gone, or never checked in) the server cannot tell.
pub(crate) fn stall_reason(
    daemon_last_seen: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    threshold: Duration,
) -> DiscoveryTerminalReason {
    match daemon_last_seen {
        None => DiscoveryTerminalReason::StalledNoUpdates,
        Some(seen) if now.signed_duration_since(seen) <= threshold => {
            DiscoveryTerminalReason::SessionSilent
        }
        Some(_) => DiscoveryTerminalReason::DaemonOffline,
    }
}

/// The error a stalled session is recorded with, for the reason [`stall_reason`] chose.
fn stall_error(reason: DiscoveryTerminalReason) -> &'static str {
    match reason {
        DiscoveryTerminalReason::DaemonOffline => {
            "Session stalled - the daemon stopped checking in with the server"
        }
        DiscoveryTerminalReason::SessionSilent => {
            "Session stalled - the daemon is checking in but sent no updates for this session for more than 5 minutes"
        }
        DiscoveryTerminalReason::UserCancelled => {
            "Cancelled - the daemon was deleted before it stopped the session"
        }
        _ => "Session stalled - no updates received from daemon for more than 5 minutes",
    }
}

/// A session the stall sweep ended, and the queued session promoted in its place.
pub(crate) struct ReapedSession {
    pub session: DiscoveryUpdatePayload,
    pub promoted: Option<PromotedSession>,
    /// The phase the run was in when it stalled; `session.phase` is now `Failed`, or `Cancelled`
    /// for a cancelled session ended with its deleted daemon.
    pub previous_phase: DiscoveryPhase,
}

/// Fail and remove stalled sessions, each with the reason given for it, returning them as
/// recorded.
///
/// Each reaped session leaves `sessions`, its daemon's queue and `discovery_sessions`, and a
/// `Queued` session at the head of the queue is promoted. Its stamp in `last_updated` stays as a
/// tombstone, so a daemon still running the session cannot bring it back (see [`apply_update`]);
/// the tombstone is evicted once the daemon has been quiet for the stall threshold.
pub(crate) fn reap(
    maps: &mut SessionMaps,
    stalled: &[(Uuid, DiscoveryTerminalReason)],
    now: DateTime<Utc>,
) -> Vec<ReapedSession> {
    let mut reaped = Vec::new();

    for (session_id, reason) in stalled {
        let Some(mut session) = maps.sessions.remove(session_id) else {
            continue;
        };
        let daemon_id = session.daemon_id;
        let last_update_at = maps.last_updated.get(session_id).copied();
        // Restamp the tombstone. The old stamp is already past the stall threshold, which is why
        // the session was reaped, so the next sweep would evict it and the daemon's late terminal
        // update would be recorded as a second run.
        maps.last_updated.insert(*session_id, now);
        let previous_phase = session.phase;

        session.phase = if matches!(reason, DiscoveryTerminalReason::UserCancelled) {
            DiscoveryPhase::Cancelled
        } else {
            DiscoveryPhase::Failed
        };
        session.error = Some(stall_error(*reason).to_string());
        session.finished_at = Some(now);
        session.reason = Some(*reason);
        session.last_update_at = last_update_at;

        let promoted = remove_from_queue_and_promote_head(maps, daemon_id, *session_id, now);
        maps.discovery_sessions.retain(|_, sid| sid != session_id);
        // The daemon's pull cancellation, if the sweep just set one, stays: it is how a DaemonPoll
        // daemon still running this session learns to stop. It is sent once, on the daemon's next
        // poll (see `cancellation_to_deliver`).

        reaped.push(ReapedSession {
            session,
            promoted,
            previous_phase,
        });
    }

    reaped
}

/// A queued session promoted by the old-session sweep, with the daemon and site it belongs to.
pub(crate) struct SweptPromotion {
    pub daemon_id: Uuid,
    pub site_id: Uuid,
    pub promoted: PromotedSession,
}

/// Remove sessions that finished before `cutoff`, and discovery mappings nothing is using.
///
/// A removed session also leaves its daemon's queue, and a `Queued` session left at the head is
/// promoted, as when any session finishes; before, this sweep removed the head and promoted
/// nothing, so the rest of the queue waited on a session that was gone.
///
/// A discovery mapping is orphaned when its session has left the maps and its tombstone has
/// expired too. The tombstone check keeps this off mappings `finish_terminal` is still using:
/// that work runs after the session leaves the maps and removes the mapping last, and it finishes
/// long before a tombstone expires. What it does catch is a mapping whose removal never ran, which
/// otherwise refuses every restart of that discovery as already running.
pub(crate) fn sweep_old(
    maps: &mut SessionMaps,
    cutoff: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Vec<SweptPromotion> {
    let old: Vec<Uuid> = maps
        .sessions
        .iter()
        .filter(|(_, s)| s.finished_at.is_some_and(|finished| finished < cutoff))
        .map(|(id, _)| *id)
        .collect();

    let mut promotions = Vec::new();
    for session_id in old {
        let Some(session) = maps.sessions.remove(&session_id) else {
            continue;
        };
        maps.pull_cancellations.remove(&session.daemon_id);
        maps.discovery_sessions.retain(|_, sid| *sid != session_id);
        if let Some(promoted) =
            remove_from_queue_and_promote_head(maps, session.daemon_id, session_id, now)
        {
            promotions.push(SweptPromotion {
                daemon_id: session.daemon_id,
                site_id: session.site_id,
                promoted,
            });
        }
        tracing::debug!(session_id = %session_id, "Cleaned up old discovery session");
    }

    let sessions = &*maps.sessions;
    let last_updated = &*maps.last_updated;
    maps.discovery_sessions.retain(|discovery_id, session_id| {
        let in_use = sessions.contains_key(session_id) || last_updated.contains_key(session_id);
        if !in_use {
            tracing::warn!(
                discovery_id = %discovery_id,
                session_id = %session_id,
                "Removing a discovery mapping left behind by a session that is gone"
            );
        }
        in_use
    });

    promotions
}

/// Drop tombstones: stamps for sessions that have left `sessions` and gone quiet for longer than
/// `threshold`. A tombstone is what lets a redundant terminal re-delivery be recognised and ignored.
pub(crate) fn evict_tombstones(
    sessions: &HashMap<Uuid, DiscoveryUpdatePayload>,
    last_updated: &mut HashMap<Uuid, DateTime<Utc>>,
    now: DateTime<Utc>,
    threshold: Duration,
) {
    last_updated
        .retain(|id, ts| sessions.contains_key(id) || now.signed_duration_since(*ts) < threshold);
}

#[cfg(test)]
mod tests {
    use super::*;

    const THRESHOLD_MINUTES: i64 = 5;

    fn threshold() -> Duration {
        Duration::minutes(THRESHOLD_MINUTES)
    }

    #[derive(Default)]
    struct Maps {
        sessions: HashMap<Uuid, DiscoveryUpdatePayload>,
        last_updated: HashMap<Uuid, DateTime<Utc>>,
        daemon_sessions: HashMap<Uuid, Vec<Uuid>>,
        discovery_sessions: HashMap<Uuid, Uuid>,
        pull_cancellations: HashMap<Uuid, PendingCancel>,
    }

    impl Maps {
        fn borrow(&mut self) -> SessionMaps<'_> {
            SessionMaps {
                sessions: &mut self.sessions,
                last_updated: &mut self.last_updated,
                daemon_sessions: &mut self.daemon_sessions,
                discovery_sessions: &mut self.discovery_sessions,
                pull_cancellations: &mut self.pull_cancellations,
            }
        }

        /// Record a session the way `start_session` does: in the maps, at the back of its daemon's
        /// queue, mapped from its discovery.
        fn start(&mut self, daemon_id: Uuid, phase: DiscoveryPhase) -> DiscoveryUpdatePayload {
            let mut session = DiscoveryUpdatePayload::new(
                Uuid::new_v4(),
                daemon_id,
                Uuid::new_v4(),
                DiscoveryType::default(),
                Some(Uuid::new_v4()),
            );
            session.phase = phase;
            self.sessions.insert(session.session_id, session.clone());
            self.daemon_sessions
                .entry(daemon_id)
                .or_default()
                .push(session.session_id);
            self.discovery_sessions
                .insert(session.discovery_id.unwrap(), session.session_id);
            session
        }
    }

    fn with_phase(
        session: &DiscoveryUpdatePayload,
        phase: DiscoveryPhase,
    ) -> DiscoveryUpdatePayload {
        let mut update = session.clone();
        update.phase = phase;
        update
    }

    /// A stalled session as the sweep hands it to `reap`, with the cause it could not tell.
    fn stalled_as(session: &DiscoveryUpdatePayload) -> (Uuid, DiscoveryTerminalReason) {
        (
            session.session_id,
            DiscoveryTerminalReason::StalledNoUpdates,
        )
    }

    #[test]
    fn a_terminal_update_removes_the_session_and_returns_it_as_updated() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let running = maps.start(daemon, DiscoveryPhase::Scanning);
        let mut update = with_phase(&running, DiscoveryPhase::Complete);
        update.progress = 100;
        update.hosts_discovered = Some(12);

        let UpdateOutcome::Terminal(effects) = apply_update(
            &mut maps.borrow(),
            &update,
            crate::server::shared::clock::now(),
        ) else {
            panic!("a Complete update is terminal");
        };

        assert!(!maps.sessions.contains_key(&running.session_id));
        assert_eq!(effects.session.progress, 100);
        assert_eq!(effects.session.hosts_discovered, Some(12));
        assert_eq!(effects.parent_discovery_id, running.discovery_id);
    }

    #[test]
    fn a_terminal_update_promotes_the_next_queued_session_and_starts_its_clock() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let running = maps.start(daemon, DiscoveryPhase::Scanning);
        let queued = maps.start(daemon, DiscoveryPhase::Queued);
        let now = crate::server::shared::clock::now();

        let UpdateOutcome::Terminal(effects) = apply_update(
            &mut maps.borrow(),
            &with_phase(&running, DiscoveryPhase::Complete),
            now,
        ) else {
            panic!("a Complete update is terminal");
        };

        assert_eq!(
            maps.sessions[&queued.session_id].phase,
            DiscoveryPhase::Pending
        );
        assert_eq!(maps.last_updated.get(&queued.session_id), Some(&now));
        assert_eq!(maps.daemon_sessions[&daemon], vec![queued.session_id]);
        assert_eq!(
            effects.promoted.map(|p| p.session_id),
            Some(queued.session_id)
        );
    }

    #[test]
    fn a_repeated_terminal_update_for_a_finished_session_is_ignored() {
        let mut maps = Maps::default();
        let running = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);
        let complete = with_phase(&running, DiscoveryPhase::Complete);
        apply_update(
            &mut maps.borrow(),
            &complete,
            crate::server::shared::clock::now(),
        );

        let outcome = apply_update(
            &mut maps.borrow(),
            &complete,
            crate::server::shared::clock::now(),
        );

        assert!(matches!(outcome, UpdateOutcome::Ignored));
        assert!(!maps.sessions.contains_key(&running.session_id));
    }

    #[test]
    fn an_update_for_a_session_the_server_never_saw_recreates_it() {
        // A server restart empties every map while the daemon keeps scanning.
        let mut maps = Maps::default();
        let mut update = DiscoveryUpdatePayload::new(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            DiscoveryType::default(),
            Some(Uuid::new_v4()),
        );
        update.phase = DiscoveryPhase::Scanning;

        let outcome = apply_update(
            &mut maps.borrow(),
            &update,
            crate::server::shared::clock::now(),
        );

        assert!(matches!(outcome, UpdateOutcome::Progress));
        assert!(maps.sessions.contains_key(&update.session_id));
        assert_eq!(
            maps.daemon_sessions[&update.daemon_id],
            vec![update.session_id]
        );
        assert_eq!(
            maps.discovery_sessions.get(&update.discovery_id.unwrap()),
            Some(&update.session_id)
        );
    }

    #[test]
    fn the_stall_sweep_never_selects_sessions_that_are_waiting_their_turn() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let queued = maps.start(daemon, DiscoveryPhase::Queued);
        let awaiting = maps.start(Uuid::new_v4(), DiscoveryPhase::AwaitingSnapshot);
        let silent = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);
        let long_ago = crate::server::shared::clock::now() - Duration::hours(3);
        for id in [queued.session_id, awaiting.session_id, silent.session_id] {
            maps.last_updated.insert(id, long_ago);
        }

        let stalled: Vec<Uuid> = select_stalled(
            &maps.sessions,
            &maps.last_updated,
            crate::server::shared::clock::now(),
            threshold(),
        )
        .into_iter()
        .map(|s| s.session_id)
        .collect();

        assert_eq!(stalled, vec![silent.session_id]);
    }

    /// Deleting a daemon that stopped checking in reaps the sessions it was handed, which is what
    /// refused the delete. Another daemon's running session stays.
    /// Deleting a daemon checking in is refused only for a session the user can cancel and
    /// hasn't. Cancelling the scan clears it, and an interface refresh, which the session list
    /// doesn't show, never refuses.
    #[test]
    fn only_a_shown_session_with_no_cancel_refuses_the_delete() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let refuses = |maps: &Maps| {
            daemon_has_uncancelled_session(
                &maps.sessions,
                &maps.daemon_sessions,
                &maps.pull_cancellations,
                daemon,
            )
        };

        let mut refresh = maps.start(daemon, DiscoveryPhase::Scanning);
        refresh.discovery_type = DiscoveryType::InterfaceRefresh {
            host_id: Uuid::new_v4(),
        };
        maps.sessions.insert(refresh.session_id, refresh);
        maps.start(daemon, DiscoveryPhase::Queued);
        assert!(!refuses(&maps));

        let scan = maps.start(daemon, DiscoveryPhase::Scanning);
        assert!(refuses(&maps));

        request_cancel(
            &mut maps.pull_cancellations,
            daemon,
            scan.session_id,
            crate::server::shared::clock::now(),
        );
        assert!(!refuses(&maps));
    }

    #[test]
    fn ending_an_inactive_daemons_sessions_ends_all_of_them_and_promotes_none() {
        let mut maps = Maps::default();
        let inactive = Uuid::new_v4();
        let other = Uuid::new_v4();
        maps.start(inactive, DiscoveryPhase::Starting);
        maps.start(inactive, DiscoveryPhase::Queued);
        maps.start(inactive, DiscoveryPhase::Queued);
        let elsewhere = maps.start(other, DiscoveryPhase::Scanning);

        let ended: Vec<_> =
            sessions_to_end_for_daemon(&maps.sessions, &maps.daemon_sessions, inactive)
                .into_iter()
                .map(|id| (id, DiscoveryTerminalReason::DaemonOffline))
                .collect();
        let reaped = reap(
            &mut maps.borrow(),
            &ended,
            crate::server::shared::clock::now(),
        );

        assert_eq!(reaped.len(), 3);
        assert!(reaped.iter().all(|r| r.promoted.is_none()));
        assert!(!maps.sessions.values().any(|s| s.daemon_id == inactive));
        assert!(maps.sessions.contains_key(&elsewhere.session_id));
    }

    #[test]
    fn reaping_a_stalled_session_promotes_the_next_queued_one_and_starts_its_clock() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let stalled = maps.start(daemon, DiscoveryPhase::Scanning);
        let queued = maps.start(daemon, DiscoveryPhase::Queued);
        let now = crate::server::shared::clock::now();

        let reaped = reap(&mut maps.borrow(), &[stalled_as(&stalled)], now);

        assert_eq!(reaped.len(), 1);
        assert_eq!(reaped[0].session.phase, DiscoveryPhase::Failed);
        assert!(!maps.sessions.contains_key(&stalled.session_id));
        assert_eq!(
            maps.sessions[&queued.session_id].phase,
            DiscoveryPhase::Pending
        );
        assert_eq!(maps.last_updated.get(&queued.session_id), Some(&now));
        assert_eq!(
            reaped[0].promoted.as_ref().map(|p| p.session_id),
            Some(queued.session_id)
        );
    }

    fn terminal_reason(
        maps: &mut Maps,
        running: &DiscoveryUpdatePayload,
        phase: DiscoveryPhase,
        sent: Option<DiscoveryTerminalReason>,
    ) -> Option<DiscoveryTerminalReason> {
        let mut update = with_phase(running, phase);
        update.reason = sent;
        match apply_update(
            &mut maps.borrow(),
            &update,
            crate::server::shared::clock::now(),
        ) {
            UpdateOutcome::Terminal(effects) => effects.session.reason,
            _ => panic!("{phase:?} is terminal"),
        }
    }

    #[test]
    fn a_finished_session_is_recorded_with_why_it_ended() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();

        let complete = maps.start(daemon, DiscoveryPhase::Scanning);
        let cancelled = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);
        let failed = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);

        assert_eq!(
            terminal_reason(&mut maps, &complete, DiscoveryPhase::Complete, None),
            Some(DiscoveryTerminalReason::Completed)
        );
        assert_eq!(
            terminal_reason(&mut maps, &cancelled, DiscoveryPhase::Cancelled, None),
            Some(DiscoveryTerminalReason::UserCancelled)
        );
        assert_eq!(
            terminal_reason(&mut maps, &failed, DiscoveryPhase::Failed, None),
            Some(DiscoveryTerminalReason::DaemonReportedFailure)
        );
    }

    #[test]
    fn a_daemon_keeps_only_the_reasons_only_it_can_know() {
        let mut maps = Maps::default();
        let watchdog = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);
        let overreach = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);

        assert_eq!(
            terminal_reason(
                &mut maps,
                &watchdog,
                DiscoveryPhase::Failed,
                Some(DiscoveryTerminalReason::WatchdogTimeout)
            ),
            Some(DiscoveryTerminalReason::WatchdogTimeout)
        );
        // A stall is the server's verdict to make, not the daemon's.
        assert_eq!(
            terminal_reason(
                &mut maps,
                &overreach,
                DiscoveryPhase::Failed,
                Some(DiscoveryTerminalReason::StalledNoUpdates)
            ),
            Some(DiscoveryTerminalReason::DaemonReportedFailure)
        );
    }

    #[test]
    fn a_daemon_still_running_a_reaped_session_cannot_bring_it_back() {
        let mut maps = Maps::default();
        let stalled = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);
        maps.last_updated.insert(
            stalled.session_id,
            crate::server::shared::clock::now() - Duration::minutes(10),
        );
        reap(
            &mut maps.borrow(),
            &[stalled_as(&stalled)],
            crate::server::shared::clock::now(),
        );
        // The stall sweep's next pass runs before the daemon's late update arrives.
        evict_tombstones(
            &maps.sessions,
            &mut maps.last_updated,
            crate::server::shared::clock::now() + Duration::minutes(1),
            threshold(),
        );

        for phase in [DiscoveryPhase::Scanning, DiscoveryPhase::Failed] {
            let late = apply_update(
                &mut maps.borrow(),
                &with_phase(&stalled, phase),
                crate::server::shared::clock::now() + Duration::minutes(1),
            );
            assert!(matches!(late, UpdateOutcome::Ignored));
        }
        assert!(!maps.sessions.contains_key(&stalled.session_id));
    }

    #[test]
    fn sweeping_an_old_session_promotes_the_session_queued_behind_it() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let old = maps.start(daemon, DiscoveryPhase::Scanning);
        let queued = maps.start(daemon, DiscoveryPhase::Queued);
        maps.sessions.get_mut(&old.session_id).unwrap().finished_at =
            Some(crate::server::shared::clock::now() - Duration::hours(30));

        let promotions = sweep_old(
            &mut maps.borrow(),
            crate::server::shared::clock::now() - Duration::hours(24),
            crate::server::shared::clock::now(),
        );

        assert!(!maps.sessions.contains_key(&old.session_id));
        assert_eq!(
            maps.sessions[&queued.session_id].phase,
            DiscoveryPhase::Pending
        );
        assert_eq!(
            promotions.first().map(|p| p.promoted.session_id),
            Some(queued.session_id)
        );
    }

    #[test]
    fn a_discovery_mapping_is_swept_only_once_its_session_and_tombstone_are_both_gone() {
        let mut maps = Maps::default();
        let orphaned_discovery = Uuid::new_v4();
        let finishing_discovery = Uuid::new_v4();
        let finishing_session = Uuid::new_v4();
        maps.discovery_sessions
            .insert(orphaned_discovery, Uuid::new_v4());
        // Left the maps a moment ago; its post-lock work still needs the mapping.
        maps.discovery_sessions
            .insert(finishing_discovery, finishing_session);
        maps.last_updated
            .insert(finishing_session, crate::server::shared::clock::now());

        sweep_old(
            &mut maps.borrow(),
            crate::server::shared::clock::now() - Duration::hours(24),
            crate::server::shared::clock::now(),
        );

        assert!(!maps.discovery_sessions.contains_key(&orphaned_discovery));
        assert!(maps.discovery_sessions.contains_key(&finishing_discovery));
    }

    /// The session list and the stream carry when the daemon last reported a running session, so
    /// a client that connects after it went quiet can tell how long it has been silent.
    #[test]
    fn a_running_session_records_when_its_daemon_last_reported() {
        let mut maps = Maps::default();
        let running = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);
        let heard = crate::server::shared::clock::now() - Duration::seconds(120);

        let outcome = apply_update(&mut maps.borrow(), &running, heard);

        assert!(matches!(outcome, UpdateOutcome::Progress));
        assert_eq!(
            maps.sessions[&running.session_id].last_update_at,
            Some(heard)
        );
    }

    #[test]
    fn a_failure_the_server_decides_keeps_its_reason_and_when_the_daemon_was_last_heard() {
        let mut maps = Maps::default();
        let running = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);
        let last_heard = crate::server::shared::clock::now() - Duration::seconds(40);
        maps.last_updated.insert(running.session_id, last_heard);
        let mut failure = with_phase(&running, DiscoveryPhase::Failed);
        failure.reason = Some(DiscoveryTerminalReason::DaemonRestarted);

        let UpdateOutcome::Terminal(effects) = apply_server_update(
            &mut maps.borrow(),
            &failure,
            crate::server::shared::clock::now(),
        ) else {
            panic!("a Failed update is terminal");
        };

        assert_eq!(
            effects.session.reason,
            Some(DiscoveryTerminalReason::DaemonRestarted)
        );
        assert_eq!(effects.session.last_update_at, Some(last_heard));
    }

    #[test]
    fn the_server_cannot_end_a_session_it_is_not_tracking() {
        let mut maps = Maps::default();
        let mut failure = DiscoveryUpdatePayload::new(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            DiscoveryType::default(),
            Some(Uuid::new_v4()),
        );
        failure.phase = DiscoveryPhase::Failed;

        let outcome = apply_server_update(
            &mut maps.borrow(),
            &failure,
            crate::server::shared::clock::now(),
        );

        assert!(matches!(outcome, UpdateOutcome::Ignored));
        assert!(maps.sessions.is_empty());
    }

    #[test]
    fn a_cancel_for_a_reaped_session_reaches_its_polling_daemon_once() {
        // The sweep flags a DaemonPoll daemon's session for cancellation, then reaps it. The flag
        // is the only way that daemon learns to stop.
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let stalled = maps.start(daemon, DiscoveryPhase::Scanning);
        request_cancel(
            &mut maps.pull_cancellations,
            daemon,
            stalled.session_id,
            crate::server::shared::clock::now(),
        );

        reap(
            &mut maps.borrow(),
            &[stalled_as(&stalled)],
            crate::server::shared::clock::now(),
        );

        // Sent once, then gone: the session it names has ended, and a daemon that predates the
        // session id would apply a second one to whatever it runs next.
        assert_eq!(deliver(&mut maps, daemon), Some(stalled.session_id));
        assert_eq!(deliver(&mut maps, daemon), None);
    }

    fn deliver(maps: &mut Maps, daemon_id: Uuid) -> Option<Uuid> {
        cancellation_to_deliver(&maps.sessions, &mut maps.pull_cancellations, daemon_id)
    }

    #[test]
    fn a_cancel_is_sent_on_every_poll_until_the_session_ends() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let running = maps.start(daemon, DiscoveryPhase::Scanning);
        request_cancel(
            &mut maps.pull_cancellations,
            daemon,
            running.session_id,
            crate::server::shared::clock::now(),
        );

        assert_eq!(deliver(&mut maps, daemon), Some(running.session_id));
        assert_eq!(deliver(&mut maps, daemon), Some(running.session_id));

        apply_update(
            &mut maps.borrow(),
            &with_phase(&running, DiscoveryPhase::Cancelled),
            crate::server::shared::clock::now(),
        );

        assert_eq!(deliver(&mut maps, daemon), None);
    }

    #[test]
    fn asking_again_does_not_push_back_the_cancel_deadline() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let running = maps.start(daemon, DiscoveryPhase::Scanning);
        let first = crate::server::shared::clock::now();
        request_cancel(
            &mut maps.pull_cancellations,
            daemon,
            running.session_id,
            first,
        );
        request_cancel(
            &mut maps.pull_cancellations,
            daemon,
            running.session_id,
            first + Duration::seconds(90),
        );

        let ended =
            end_overdue_cancels(&mut maps.borrow(), first + CANCEL_DEADLINE, CANCEL_DEADLINE);

        assert_eq!(ended.len(), 1);
    }

    #[test]
    fn the_server_ends_a_cancelled_session_its_daemon_keeps_running_at_the_deadline() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let running = maps.start(daemon, DiscoveryPhase::Scanning);
        let requested = crate::server::shared::clock::now();
        request_cancel(
            &mut maps.pull_cancellations,
            daemon,
            running.session_id,
            requested,
        );

        let early = requested + CANCEL_DEADLINE - Duration::seconds(1);
        assert!(end_overdue_cancels(&mut maps.borrow(), early, CANCEL_DEADLINE).is_empty());
        assert!(maps.sessions.contains_key(&running.session_id));

        let due = requested + CANCEL_DEADLINE;
        let ended = end_overdue_cancels(&mut maps.borrow(), due, CANCEL_DEADLINE);

        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].session.phase, DiscoveryPhase::Cancelled);
        assert_eq!(
            ended[0].session.reason,
            Some(DiscoveryTerminalReason::UserCancelled)
        );
        assert!(!maps.sessions.contains_key(&running.session_id));
        // A daemon frozen through the deadline still has the session; its next poll tells it to stop.
        assert_eq!(deliver(&mut maps, daemon), Some(running.session_id));
        assert_eq!(deliver(&mut maps, daemon), None);
        // The daemon's heartbeats for it, should they continue, do not bring it back.
        let heartbeat = apply_update(
            &mut maps.borrow(),
            &with_phase(&running, DiscoveryPhase::Scanning),
            due + Duration::seconds(30),
        );
        assert!(matches!(heartbeat, UpdateOutcome::Ignored));
        assert!(!maps.sessions.contains_key(&running.session_id));
    }

    #[test]
    fn once_the_server_ends_an_ignored_cancel_the_next_queued_session_is_dispatched() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let running = maps.start(daemon, DiscoveryPhase::Scanning);
        let queued = maps.start(daemon, DiscoveryPhase::Queued);
        let requested = crate::server::shared::clock::now();
        request_cancel(
            &mut maps.pull_cancellations,
            daemon,
            running.session_id,
            requested,
        );
        assert!(daemon_has_dispatched_session(
            &maps.sessions,
            &maps.daemon_sessions,
            daemon
        ));

        end_overdue_cancels(
            &mut maps.borrow(),
            requested + CANCEL_DEADLINE,
            CANCEL_DEADLINE,
        );

        assert!(!daemon_has_dispatched_session(
            &maps.sessions,
            &maps.daemon_sessions,
            daemon
        ));
        let next: Vec<Uuid> =
            pending_sessions_for_daemon(&maps.sessions, &maps.daemon_sessions, daemon)
                .into_iter()
                .map(|s| s.session_id)
                .collect();
        assert_eq!(next, vec![queued.session_id]);
    }

    #[test]
    fn an_update_without_activity_keeps_the_activity_already_recorded() {
        let mut maps = Maps::default();
        let running = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);
        let advanced = crate::server::shared::clock::now() - Duration::minutes(3);
        let mut progress = with_phase(&running, DiscoveryPhase::Scanning);
        progress.last_activity_at = Some(advanced);
        apply_update(
            &mut maps.borrow(),
            &progress,
            crate::server::shared::clock::now(),
        );

        apply_update(
            &mut maps.borrow(),
            &with_phase(&running, DiscoveryPhase::Scanning),
            crate::server::shared::clock::now(),
        );

        assert_eq!(
            maps.sessions[&running.session_id].last_activity_at,
            Some(advanced)
        );
    }

    #[test]
    fn after_a_restart_a_finished_session_is_recorded_and_its_heartbeats_do_not_recreate_it() {
        // A server restart empties the maps, tombstones included, while the daemon runs on. The
        // daemon then ends the session itself and reports it.
        let mut maps = Maps::default();
        let mut cancelled = DiscoveryUpdatePayload::new(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            DiscoveryType::default(),
            Some(Uuid::new_v4()),
        );
        cancelled.phase = DiscoveryPhase::Cancelled;
        let daemon = cancelled.daemon_id;

        let outcome = apply_update(
            &mut maps.borrow(),
            &cancelled,
            crate::server::shared::clock::now(),
        );

        assert!(matches!(outcome, UpdateOutcome::Terminal(_)));
        assert!(maps.sessions.is_empty());
        assert!(!daemon_has_dispatched_session(
            &maps.sessions,
            &maps.daemon_sessions,
            daemon
        ));

        let late = apply_update(
            &mut maps.borrow(),
            &with_phase(&cancelled, DiscoveryPhase::Scanning),
            crate::server::shared::clock::now(),
        );

        assert!(matches!(late, UpdateOutcome::Ignored));
        assert!(maps.sessions.is_empty());
    }

    #[test]
    fn a_reaped_session_records_why_and_when_it_was_last_heard_from() {
        let mut maps = Maps::default();
        let stalled = maps.start(Uuid::new_v4(), DiscoveryPhase::Scanning);
        let last_heard = crate::server::shared::clock::now() - Duration::minutes(7);
        maps.last_updated.insert(stalled.session_id, last_heard);

        let reaped = reap(
            &mut maps.borrow(),
            &[(stalled.session_id, DiscoveryTerminalReason::SessionSilent)],
            crate::server::shared::clock::now(),
        );

        assert_eq!(
            reaped[0].session.reason,
            Some(DiscoveryTerminalReason::SessionSilent)
        );
        assert_eq!(reaped[0].session.last_update_at, Some(last_heard));
    }

    #[test]
    fn a_stall_names_its_cause_from_when_the_daemon_last_checked_in() {
        let now = crate::server::shared::clock::now();
        let seen = |ago: i64| Some(now - Duration::seconds(ago));

        assert_eq!(
            stall_reason(seen(30), now, threshold()),
            DiscoveryTerminalReason::SessionSilent
        );
        assert_eq!(
            stall_reason(seen(THRESHOLD_MINUTES * 60 + 1), now, threshold()),
            DiscoveryTerminalReason::DaemonOffline
        );
        assert_eq!(
            stall_reason(None, now, threshold()),
            DiscoveryTerminalReason::StalledNoUpdates
        );
    }

    #[test]
    fn a_session_its_daemon_dropped_ends_and_the_next_queued_one_starts() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let dropped = maps.start(daemon, DiscoveryPhase::Starting);
        let queued = maps.start(daemon, DiscoveryPhase::Queued);
        let mut failure = with_phase(&dropped, DiscoveryPhase::Failed);
        failure.reason = Some(DiscoveryTerminalReason::DaemonDroppedSession);

        let UpdateOutcome::Terminal(effects) = apply_server_update(
            &mut maps.borrow(),
            &failure,
            crate::server::shared::clock::now(),
        ) else {
            panic!("a server-decided failure is terminal");
        };

        assert_eq!(
            effects.promoted.map(|p| p.session_id),
            Some(queued.session_id)
        );
        assert_eq!(
            maps.sessions[&queued.session_id].phase,
            DiscoveryPhase::Pending
        );
    }

    #[test]
    fn a_session_waiting_for_a_snapshot_is_not_promoted_when_the_one_ahead_finishes() {
        let mut maps = Maps::default();
        let daemon = Uuid::new_v4();
        let running = maps.start(daemon, DiscoveryPhase::Scanning);
        let awaiting = maps.start(daemon, DiscoveryPhase::AwaitingSnapshot);

        let UpdateOutcome::Terminal(effects) = apply_update(
            &mut maps.borrow(),
            &with_phase(&running, DiscoveryPhase::Complete),
            crate::server::shared::clock::now(),
        ) else {
            panic!("a Complete update is terminal");
        };

        assert!(effects.promoted.is_none());
        assert_eq!(
            maps.sessions[&awaiting.session_id].phase,
            DiscoveryPhase::AwaitingSnapshot
        );
    }

    #[test]
    fn cancelling_a_pending_session_promotes_a_queued_one_but_not_one_awaiting_a_snapshot() {
        let now = crate::server::shared::clock::now();
        for (behind, promoted) in [
            (DiscoveryPhase::Queued, true),
            (DiscoveryPhase::AwaitingSnapshot, false),
        ] {
            let mut maps = Maps::default();
            let daemon = Uuid::new_v4();
            let pending = maps.start(daemon, DiscoveryPhase::Pending);
            let next = maps.start(daemon, behind);

            let result = cancel_undispatched(&mut maps.borrow(), pending.session_id, now);

            assert!(!maps.sessions.contains_key(&pending.session_id));
            assert!(
                !maps
                    .discovery_sessions
                    .values()
                    .any(|sid| *sid == pending.session_id)
            );
            assert_eq!(result.is_some(), promoted, "behind: {behind:?}");
            let expected = if promoted {
                DiscoveryPhase::Pending
            } else {
                behind
            };
            assert_eq!(maps.sessions[&next.session_id].phase, expected);
        }
    }
}
