//! Which servers hold a slot on the organization's license key. Production and non-production
//! servers take slots from separate limits. A server that has not checked in takes none.

use chrono::{DateTime, Utc};

use super::base::Server;
use crate::server::license::online::InstanceUsage;

/// How many production and non-production servers one online key covers. `None` is no cap.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InstanceLimits {
    pub production: Option<u32>,
    pub non_production: Option<u32>,
}

impl InstanceLimits {
    /// The limit for one class of server.
    pub fn for_class(&self, non_production: bool) -> Option<u32> {
        if non_production {
            self.non_production
        } else {
            self.production
        }
    }
}

/// The active servers of one class at `now`, in the order they take slots.
fn active_in_class(servers: &[Server], non_production: bool, now: DateTime<Utc>) -> Vec<&Server> {
    let mut active: Vec<&Server> = servers
        .iter()
        .filter(|s| s.is_non_production() == non_production && s.is_active_at(now))
        .collect();
    active.sort_by_key(|s| (s.base.active_since, s.id));
    active
}

/// How many of `servers` count against each limit at `now`.
pub fn usage(servers: &[Server], limits: InstanceLimits, now: DateTime<Utc>) -> InstanceUsage {
    let count = |non_production| {
        u32::try_from(active_in_class(servers, non_production, now).len()).unwrap_or(u32::MAX)
    };
    InstanceUsage {
        active: count(false),
        limit: limits.production,
        non_production_active: count(true),
        non_production_limit: limits.non_production,
    }
}

/// Whether `server` holds one of its class's slots at `now`. Active servers take a class's slots
/// in `active_since` order, so a server that arrives past the limit is the one refused. `None` is
/// no cap.
pub fn holds_slot(
    servers: &[Server],
    server: &Server,
    limits: InstanceLimits,
    now: DateTime<Utc>,
) -> bool {
    let Some(limit) = limits.for_class(server.is_non_production()) else {
        return true;
    };
    active_in_class(servers, server.is_non_production(), now)
        .iter()
        .take(usize::try_from(limit).unwrap_or(usize::MAX))
        .any(|s| s.id == server.id)
}

/// Whether `server` is refused an entitlement at `now`: it is past its class's limit and its
/// latest check-in said which class it is. A server too old to say is counted but never refused.
pub fn is_refused(
    servers: &[Server],
    server: &Server,
    limits: InstanceLimits,
    now: DateTime<Utc>,
) -> bool {
    server.base.non_production.is_some() && !holds_slot(servers, server, limits, now)
}
