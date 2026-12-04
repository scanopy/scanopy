//! What a value an Issue carries changes about how the Issue reads: a daemon's health, a failed
//! scan's terminal reason, a run warning's code. Each is the Issue's driver ([`Issue::driver`]),
//! and every value it leaves `None` falls back to the Issue type's own.

use super::*;

/// The Issue-facing values a driver overrides. The email reads them through the `Issue` resolvers
/// ([`Issue::title`], [`Issue::fix`], …), and the UI from the driver's fixture `metadata`, which
/// [`IssueOverrides::issue_metadata`] writes under the same keys for every driver.
pub trait IssueOverrides {
    /// What the Issue is called. A name may carry `{integration}` or `{vm}`, which
    /// [`Issue::title`] fills.
    fn issue_name(&self) -> Option<&'static str> {
        None
    }

    /// What is wrong, in one sentence with no slots.
    fn issue_sentence(&self) -> Option<&'static str> {
        None
    }

    fn issue_priority(&self) -> Option<IssuePriority> {
        None
    }

    fn issue_category(&self) -> Option<IssueCategory> {
        None
    }

    fn issue_fix(&self) -> Option<IssueFix> {
        None
    }

    /// The overrides this driver sets, for its `TypeMetadataProvider::metadata`. A value left
    /// `None` is absent, so the UI falls back to the type's.
    fn issue_metadata(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut map = serde_json::Map::new();
        let mut put = |key: &str, value: serde_json::Value| {
            if !value.is_null() {
                map.insert(key.to_string(), value);
            }
        };
        put("issue_name", serde_json::json!(self.issue_name()));
        put("issue_sentence", serde_json::json!(self.issue_sentence()));
        put("issue_priority", serde_json::json!(self.issue_priority()));
        put(
            "issue_category",
            serde_json::json!(self.issue_category().map(|c| c.id())),
        );
        put("issue_fix", serde_json::json!(self.issue_fix()));
        map
    }
}
