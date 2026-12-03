//! A step's state, its list entry, and the sweep's record of it.

use super::*;

/// Where a Setup step stands.
#[derive(Serialize, Deserialize, ToSchema, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SetupItemState {
    /// Still to do.
    Open,
    /// Waiting on an earlier step. Shown disabled.
    Locked,
    /// Done once, and done for good.
    Done,
}

/// One Setup list row as the API serves it: the step, with its state.
#[derive(Serialize, Deserialize, ToSchema, Clone, Debug)]
pub struct SetupListEntry {
    pub state: SetupItemState,
    /// Whether the Setup sweep reports the step opening and clearing, and on a trial, staying open
    /// a day: a first step still Open.
    pub alerts_when_stuck: bool,
    pub item: SetupItem,
    /// Where the step's fix happens: an app-relative query and fragment, such as
    /// `?modal=create-daemon#daemons`. The row's button and the Setup digest's link both follow it.
    pub fix_path: String,
}

impl SetupListEntry {
    pub fn new(item: SetupItem, state: SetupItemState, fix_path: String) -> Self {
        Self {
            alerts_when_stuck: SetupItemDiscriminants::from(&item).alerts_when_stuck()
                && state == SetupItemState::Open,
            state,
            item,
            fix_path,
        }
    }
}

/// A first step the Setup sweep saw open, and since when.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct OpenSetupItem {
    pub item_type: SetupItemDiscriminants,
    pub open_since: DateTime<Utc>,
}
