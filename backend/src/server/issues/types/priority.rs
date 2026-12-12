//! How urgent an Issue is, which orders the Issues list, colors the Bell and sets when the sweep
//! reports an Issue stuck.

use super::*;

/// How urgent an Issue is, most urgent first.
#[derive(
    crate::server::shared::telemetry::TelemetrySafe,
    Serialize,
    Deserialize,
    ToSchema,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    EnumIter,
    IntoStaticStr,
)]
pub enum IssuePriority {
    /// Something is failing now: a daemon down, a scan that can't finish, a payment that
    /// failed.
    #[serde(alias = "Broken", alias = "Failing")]
    Critical,
    /// Something leaves the server open to attack: a default password, cookies sent in the clear,
    /// login throttling that every user shares, or a release older than the newest.
    Security,
    /// Something works only in part: a scan leaves part of the network unread, or a server
    /// runs past what the license covers while the first one keeps working.
    Degraded,
    /// Something stops working on a known date unless acted on before it.
    Deadline,
    /// Nothing is lost now; acting on it adds to what Scanopy maps.
    Improvement,
}

impl IssuePriority {
    /// How long an Issue of this priority stays open before the sweep reports it stuck, which
    /// emails it. `None` for one that is never reported. A Deadline Issue is reported at once, but
    /// its [`DeadlineWindow`] decides when it alerts: not while Distant, then once Approaching and
    /// once Imminent.
    pub fn stuck_after(self) -> Option<chrono::Duration> {
        match self {
            Self::Critical | Self::Security | Self::Deadline => Some(chrono::Duration::zero()),
            Self::Degraded => Some(chrono::Duration::hours(24)),
            Self::Improvement => None,
        }
    }

    /// How long after an Issue of this priority clears its key stays reported, so a reopen inside
    /// it isn't reported again. Zero for a Deadline, whose reopen means a new date.
    pub fn reemail_after(self) -> chrono::Duration {
        match self {
            Self::Critical => chrono::Duration::hours(24),
            Self::Security | Self::Degraded => chrono::Duration::days(7),
            Self::Deadline | Self::Improvement => chrono::Duration::zero(),
        }
    }
}

/// How close a Deadline Issue's date is, most urgent first. The alert a Deadline Issue sends
/// follows its window: none while Distant, one as it turns Approaching, an urgent one as it turns
/// Imminent.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeadlineWindow {
    /// The date is past or at most 3 days away, as the trial-ending notice is.
    Imminent,
    /// The date is at most 14 days away, as the air-gapped key expiry notice is.
    Approaching,
    /// The date is more than 14 days away.
    Distant,
}

impl DeadlineWindow {
    /// The window `deadline` is in at `now`.
    pub fn of(deadline: DateTime<Utc>, now: DateTime<Utc>) -> Self {
        let left = deadline - now;
        if left <= chrono::Duration::days(3) {
            Self::Imminent
        } else if left <= chrono::Duration::days(14) {
            Self::Approaching
        } else {
            Self::Distant
        }
    }
}

impl HasId for IssuePriority {
    fn id(&self) -> &'static str {
        self.into()
    }
}

impl EntityMetadataProvider for IssuePriority {
    fn color(&self) -> Color {
        match self {
            Self::Critical => Color::Red,
            Self::Security => Color::Orange,
            Self::Degraded => Color::Amber,
            Self::Deadline => Color::Purple,
            Self::Improvement => Color::Blue,
        }
    }

    fn icon(&self) -> Icon {
        match self {
            Self::Critical => Icon::OctagonAlert,
            Self::Security => Icon::ShieldAlert,
            Self::Degraded => Icon::TriangleAlert,
            Self::Deadline => Icon::CalendarClock,
            Self::Improvement => Icon::Lightbulb,
        }
    }
}

impl TypeMetadataProvider for IssuePriority {
    fn name(&self) -> &'static str {
        match self {
            Self::Critical => "Critical",
            Self::Security => "Security",
            Self::Degraded => "Degraded",
            Self::Deadline => "Deadline",
            Self::Improvement => "Improvement",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Critical => {
                "Something is failing now: scanning has stopped or can't finish, or a payment failed. Fix these first."
            }
            Self::Security => {
                "Something leaves your server open to attack, such as a default password or an outdated release. Everything still works."
            }
            Self::Degraded => {
                "Something works only in part, such as scans that leave part of your network unread, or a server your license doesn't cover."
            }
            Self::Deadline => "Something stops working on a known date unless you act before it.",
            Self::Improvement => "Nothing is missing now. Each one adds to what Scanopy maps.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    /// Each window includes its outer boundary: 3 days out is Imminent, 14 days out Approaching,
    /// and a date already past stays Imminent.
    #[test]
    fn deadline_windows_close_at_three_and_fourteen_days() {
        let now = crate::server::shared::clock::now();
        let at = |offset: Duration| DeadlineWindow::of(now + offset, now);
        assert_eq!(at(-Duration::days(2)), DeadlineWindow::Imminent);
        assert_eq!(at(Duration::days(3)), DeadlineWindow::Imminent);
        assert_eq!(
            at(Duration::days(3) + Duration::seconds(1)),
            DeadlineWindow::Approaching
        );
        assert_eq!(at(Duration::days(14)), DeadlineWindow::Approaching);
        assert_eq!(
            at(Duration::days(14) + Duration::seconds(1)),
            DeadlineWindow::Distant
        );
    }
}
