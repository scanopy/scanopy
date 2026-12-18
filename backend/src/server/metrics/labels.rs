//! What a Prometheus label may hold, checked by type.
//!
//! Grafana Cloud scrapes `/api/metrics`, so every label value leaves the server. A label value
//! must be a [`MetricLabel`]: a `&'static str` (a code-defined name, which covers every
//! `IntoStaticStr` enum), a release version, or one of the bounded types here. `String`, `Uuid`
//! and the network types are not, so text from a request, a device or a user cannot become a
//! label, and neither can a value that would mint a series per entity.
//!
//! `metrics::{counter,gauge,histogram}!` are disallowed by `clippy.toml`; record through
//! [`counter`], [`gauge`] and [`histogram`].

use std::borrow::Cow;

use metrics::Label;
use semver::Version;

/// A label value with a bounded set of values that carries no customer data.
pub trait MetricLabel {
    fn label_value(&self) -> Cow<'static, str>;
}

impl MetricLabel for &'static str {
    fn label_value(&self) -> Cow<'static, str> {
        Cow::Borrowed(self)
    }
}

/// Release versions are set by the release process, not by a user or a device.
impl MetricLabel for Version {
    fn label_value(&self) -> Cow<'static, str> {
        Cow::Owned(self.to_string())
    }
}

impl MetricLabel for axum::http::StatusCode {
    fn label_value(&self) -> Cow<'static, str> {
        Cow::Owned(self.as_str().to_owned())
    }
}

/// A daemon's version as a label. A version past this server's release line is `unknown`, which
/// stops a spoofed value from minting series.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum DaemonVersionLabel {
    /// The daemon reported no version, or one that doesn't parse.
    None,
    /// Newer than this server's release line.
    Unknown,
    /// The exact release.
    Release(Version),
    /// `major.minor` only, one value per release line.
    ReleaseLine { major: u64, minor: u64 },
}

impl DaemonVersionLabel {
    /// The exact release `version`, or `None`/`Unknown`.
    pub fn release(version: Option<&Version>) -> Self {
        match version {
            None => Self::None,
            Some(v)
                if crate::server::daemons::r#impl::version::is_beyond_server_release_line(v) =>
            {
                Self::Unknown
            }
            Some(v) => Self::Release(v.clone()),
        }
    }

    /// The release line of `version`, or `None`/`Unknown`.
    pub fn release_line(version: Option<&Version>) -> Self {
        match Self::release(version) {
            Self::Release(v) => Self::ReleaseLine {
                major: v.major,
                minor: v.minor,
            },
            other => other,
        }
    }
}

impl MetricLabel for DaemonVersionLabel {
    fn label_value(&self) -> Cow<'static, str> {
        match self {
            Self::None => Cow::Borrowed("none"),
            Self::Unknown => Cow::Borrowed("unknown"),
            Self::Release(version) => version.label_value(),
            Self::ReleaseLine { major, minor } => Cow::Owned(format!("{major}.{minor}")),
        }
    }
}

/// The labels of one series: each key with its value.
pub type Labels<'a> = [(&'static str, &'a dyn MetricLabel)];

fn to_labels(labels: &Labels) -> Vec<Label> {
    labels
        .iter()
        .map(|(key, value)| match value.label_value() {
            Cow::Borrowed(value) => Label::new(*key, value),
            Cow::Owned(value) => Label::new(*key, value),
        })
        .collect()
}

/// The counter `name` with `labels`.
#[allow(clippy::disallowed_macros)]
pub fn counter(name: &'static str, labels: &Labels) -> metrics::Counter {
    metrics::counter!(name, to_labels(labels))
}

/// The gauge `name` with `labels`.
#[allow(clippy::disallowed_macros)]
pub fn gauge(name: &'static str, labels: &Labels) -> metrics::Gauge {
    metrics::gauge!(name, to_labels(labels))
}

/// The histogram `name` with `labels`.
#[allow(clippy::disallowed_macros)]
pub fn histogram(name: &'static str, labels: &Labels) -> metrics::Histogram {
    metrics::histogram!(name, to_labels(labels))
}
