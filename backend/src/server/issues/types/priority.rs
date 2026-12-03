//! How urgent an Issue is, which orders the Issues list, colors the Bell and sets when the sweep
//! reports an Issue stuck.

use super::*;

/// How urgent an Issue is, most urgent first.
#[derive(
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
    #[serde(alias = "Broken")]
    Failing,
    /// Scanning runs but leaves part of the network unread.
    Degraded,
    /// Something stops working on a known date unless acted on before it.
    Deadline,
    /// Nothing is lost now; acting on it adds to what Scanopy maps.
    Improvement,
}

impl IssuePriority {
    /// How long an Issue of this priority stays open before the sweep reports it stuck, which
    /// emails it. `None` for one that is never reported.
    pub fn stuck_after(self) -> Option<chrono::Duration> {
        match self {
            Self::Failing | Self::Deadline => Some(chrono::Duration::zero()),
            Self::Degraded => Some(chrono::Duration::hours(24)),
            Self::Improvement => None,
        }
    }

    /// How long after an Issue of this priority clears its key stays reported, so a reopen inside
    /// it isn't reported again. Zero for a Deadline, whose reopen means a new date.
    pub fn reemail_after(self) -> chrono::Duration {
        match self {
            Self::Failing => chrono::Duration::hours(24),
            Self::Degraded => chrono::Duration::days(7),
            Self::Deadline | Self::Improvement => chrono::Duration::zero(),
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
            Self::Failing => Color::Red,
            Self::Degraded => Color::Amber,
            Self::Deadline => Color::Purple,
            Self::Improvement => Color::Blue,
        }
    }

    fn icon(&self) -> Icon {
        match self {
            Self::Failing => Icon::OctagonAlert,
            Self::Degraded => Icon::TriangleAlert,
            Self::Deadline => Icon::CalendarClock,
            Self::Improvement => Icon::Lightbulb,
        }
    }
}

impl TypeMetadataProvider for IssuePriority {
    fn name(&self) -> &'static str {
        match self {
            Self::Failing => "Failing",
            Self::Degraded => "Degraded",
            Self::Deadline => "Deadline",
            Self::Improvement => "Improvement",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Failing => {
                "Something is failing now: scanning has stopped or can't finish, or a payment failed. Fix these first."
            }
            Self::Degraded => "Scans run but leave part of your network unread.",
            Self::Deadline => "Something stops working on a known date unless you act before it.",
            Self::Improvement => "Nothing is missing now. Each one adds to what Scanopy maps.",
        }
    }
}
