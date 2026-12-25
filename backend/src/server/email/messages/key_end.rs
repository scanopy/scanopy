use chrono::{DateTime, Utc};

/// The day a license key stops working and its server turns read-only, seen from the moment an
/// email is sent. Stripe retries a card for longer than the key keeps working, so an email about a
/// failed payment or an ended subscription can go out on either side of that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEnd {
    WorksUntil(DateTime<Utc>),
    StoppedOn(DateTime<Utc>),
}

impl KeyEnd {
    pub fn seen_at(now: DateTime<Utc>, stops_at: DateTime<Utc>) -> Self {
        if stops_at <= now {
            Self::StoppedOn(stops_at)
        } else {
            Self::WorksUntil(stops_at)
        }
    }
}
