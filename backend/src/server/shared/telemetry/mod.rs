//! What the server may send to a telemetry service (PostHog), checked by type.
//!
//! A payload must be [`TelemetrySafe`]: every field that serializes has a safe type. `String`,
//! `IpAddr`, `Url` and `MacAddress` are not safe, so a field holding text from a device, a user
//! or an error fails to compile until it is wrapped in one of:
//!
//! - [`Redacted`]: free text that stays, with network and credential data stripped by
//!   [`redact::redact`].
//! - [`Withheld`]: never sent. A field `x` arrives as `has_x: bool`.
//! - [`Disclosed`]: sent unchanged on purpose. `#[derive(TelemetrySafe)]` refuses the field
//!   unless it says why with `#[telemetry(reason = "…")]`.
//!
//! The wrappers serialize transparently everywhere else, so persisted rows and log lines keep
//! their shape. They change only inside [`to_telemetry_value`], the one way a payload becomes
//! PostHog properties.

pub mod redact;

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    ops::{Deref, DerefMut},
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::Error as _};

pub use scanopy_macros::TelemetrySafe;

/// A value whose serialized form carries no network or credential data. See the module docs.
pub trait TelemetrySafe: Serialize {}

macro_rules! safe {
    ($($ty:ty),* $(,)?) => { $(impl TelemetrySafe for $ty {})* };
}

safe!(
    bool,
    u8,
    u16,
    u32,
    u64,
    usize,
    i8,
    i16,
    i32,
    i64,
    f32,
    f64,
    (),
    &'static str,
    uuid::Uuid,
    chrono::DateTime<chrono::Utc>,
    chrono::NaiveDate,
    // Release versions are set by the release process, not by a user or a device.
    semver::Version,
    // Out of the network/credential categories; sent on purpose and flagged for review.
    email_address::EmailAddress,
    // Stripe-defined values; `Unknown` holds a value Stripe names, not customer text.
    stripe_billing::CancellationDetailsFeedback,
    stripe_billing::CancellationDetailsReason,
    stripe_billing::SubscriptionStatus,
);

impl<T: TelemetrySafe> TelemetrySafe for Option<T> {}
impl<T: TelemetrySafe> TelemetrySafe for Vec<T> {}
impl<T: TelemetrySafe> TelemetrySafe for [T] {}
impl<T: TelemetrySafe> TelemetrySafe for Box<T> {}
impl<T: TelemetrySafe + ?Sized> TelemetrySafe for &T {}
impl<T: TelemetrySafe> TelemetrySafe for BTreeSet<T> {}
impl<K: TelemetrySafe, V: TelemetrySafe> TelemetrySafe for BTreeMap<K, V> {}

thread_local! {
    /// Set while [`to_telemetry_value`] serializes, so the wrappers know where they are going.
    static FOR_TELEMETRY: Cell<bool> = const { Cell::new(false) };
}

/// The object a [`Withheld`] value becomes inside [`to_telemetry_value`], before the field it
/// sits in is renamed.
const WITHHELD_MARKER: &str = "$scanopy_withheld";

fn for_telemetry() -> bool {
    FOR_TELEMETRY.with(Cell::get)
}

/// `value` as it is sent to a telemetry service: [`Redacted`] text redacted, each [`Withheld`]
/// field `x` replaced by `has_x: bool`.
pub fn to_telemetry_value<T: TelemetrySafe + ?Sized>(
    value: &T,
) -> serde_json::Result<serde_json::Value> {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            FOR_TELEMETRY.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(FOR_TELEMETRY.with(|flag| flag.replace(true)));
    let mut value = serde_json::to_value(value)?;
    rename_withheld(&mut value);
    Ok(value)
}

/// A payload already in the form a telemetry service receives. Built only by
/// [`TelemetryJson::new`] from a [`TelemetrySafe`] value, so holding one proves the redaction
/// and withholding have run.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct TelemetryJson(serde_json::Value);

impl TelemetryJson {
    pub fn new<T: TelemetrySafe + ?Sized>(value: &T) -> serde_json::Result<Self> {
        to_telemetry_value(value).map(Self)
    }

    pub fn as_value(&self) -> &serde_json::Value {
        &self.0
    }
}

impl TelemetrySafe for TelemetryJson {}

/// The presence flag inside a withheld marker, if `value` is one.
fn withheld_presence(value: &serde_json::Value) -> Option<bool> {
    let object = value.as_object()?;
    if object.len() != 1 {
        return None;
    }
    object.get(WITHHELD_MARKER)?.as_bool()
}

fn rename_withheld(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            let entries = std::mem::take(map);
            for (key, mut item) in entries {
                match withheld_presence(&item) {
                    Some(present) => {
                        map.insert(format!("has_{key}"), present.into());
                    }
                    None => {
                        rename_withheld(&mut item);
                        map.insert(key, item);
                    }
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items.iter_mut() {
                match withheld_presence(item) {
                    Some(present) => *item = present.into(),
                    None => rename_withheld(item),
                }
            }
        }
        _ => {
            if let Some(present) = withheld_presence(value) {
                *value = present.into();
            }
        }
    }
}

/// Whether a serialized value holds anything: not null, and not an empty string, list or object.
fn is_present(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => false,
        serde_json::Value::String(s) => !s.is_empty(),
        serde_json::Value::Array(items) => !items.is_empty(),
        serde_json::Value::Object(map) => !map.is_empty(),
        serde_json::Value::Bool(_) | serde_json::Value::Number(_) => true,
    }
}

macro_rules! transparent_wrapper {
    ($name:ident) => {
        impl<T> $name<T> {
            pub fn new(value: T) -> Self {
                Self(value)
            }

            pub fn into_inner(self) -> T {
                self.0
            }
        }

        impl<T> From<T> for $name<T> {
            fn from(value: T) -> Self {
                Self(value)
            }
        }

        impl<T> Deref for $name<T> {
            type Target = T;
            fn deref(&self) -> &T {
                &self.0
            }
        }

        impl<T> DerefMut for $name<T> {
            fn deref_mut(&mut self) -> &mut T {
                &mut self.0
            }
        }

        impl<'de, T: Deserialize<'de>> Deserialize<'de> for $name<T> {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                T::deserialize(deserializer).map(Self)
            }
        }

        impl<T: std::fmt::Display> std::fmt::Display for $name<T> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }

        impl<T: Serialize> TelemetrySafe for $name<T> {}
    };
}

/// Free text that is sent with network and credential data stripped. Serializes as `T`
/// everywhere but [`to_telemetry_value`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Redacted<T>(pub T);
transparent_wrapper!(Redacted);

impl<T: Serialize> Serialize for Redacted<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if !for_telemetry() {
            return self.0.serialize(serializer);
        }
        let mut value = serde_json::to_value(&self.0).map_err(S::Error::custom)?;
        redact::redact_json(&mut value);
        value.serialize(serializer)
    }
}

/// A value never sent to a telemetry service: a field `x` arrives as `has_x: bool`. Serializes
/// as `T` everywhere but [`to_telemetry_value`]. Wrap the `Option`, not the inner value, so an
/// absent value still reports `false`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Withheld<T>(pub T);
transparent_wrapper!(Withheld);

impl<T: Serialize> Serialize for Withheld<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if !for_telemetry() {
            return self.0.serialize(serializer);
        }
        let present = is_present(&serde_json::to_value(&self.0).map_err(S::Error::custom)?);
        let mut marker = serde_json::Map::new();
        marker.insert(WITHHELD_MARKER.to_string(), present.into());
        serde_json::Value::Object(marker).serialize(serializer)
    }
}

/// A value sent unchanged on purpose. The field holding it states why with
/// `#[telemetry(reason = "…")]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Disclosed<T>(pub T);
transparent_wrapper!(Disclosed);

impl<T: Serialize> Serialize for Disclosed<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize, TelemetrySafe, Debug, PartialEq)]
    struct Payload {
        id: uuid::Uuid,
        detail: Redacted<String>,
        error_reason: Withheld<Option<String>>,
        url: Withheld<Option<String>>,
        #[telemetry(reason = "a fixed campaign name")]
        campaign: Disclosed<String>,
        nested: Vec<Inner>,
    }

    #[derive(Serialize, Deserialize, TelemetrySafe, Debug, PartialEq)]
    struct Inner {
        note: Redacted<String>,
    }

    fn poisoned() -> Payload {
        Payload {
            id: uuid::Uuid::nil(),
            detail: Redacted(
                "snmp to 10.0.0.5 (nas.local, 00:1a:2b:3c:4d:5e) community: public".into(),
            ),
            error_reason: Withheld(Some("connect 192.168.1.1 refused".into())),
            url: Withheld(None),
            campaign: Disclosed("trial_ending".into()),
            nested: vec![Inner {
                note: Redacted("see https://admin:pw@router.lan/".into()),
            }],
        }
    }

    /// Network and credential data in any wrapped field is gone from what telemetry receives.
    #[test]
    fn telemetry_value_carries_no_poisoned_value() {
        let sent = to_telemetry_value(&poisoned()).expect("serializes");
        let text = sent.to_string();
        for leaked in [
            "10.0.0.5",
            "nas.local",
            "00:1a:2b:3c:4d:5e",
            "public",
            "192.168.1.1",
            "router.lan",
            "pw@",
        ] {
            assert!(!text.contains(leaked), "{leaked} reached telemetry: {text}");
        }
        assert_eq!(sent["has_error_reason"], true);
        assert_eq!(sent["has_url"], false);
        assert!(sent.get("error_reason").is_none());
        assert_eq!(sent["campaign"], "trial_ending");
    }

    /// Outside telemetry the wrappers are invisible: the stored JSON round-trips unchanged.
    #[test]
    fn wrappers_serialize_transparently_for_storage() {
        let payload = poisoned();
        let stored = serde_json::to_value(&payload).expect("serializes");
        assert_eq!(stored["error_reason"], "connect 192.168.1.1 refused");
        assert_eq!(
            stored["detail"].as_str().map(|s| s.contains("10.0.0.5")),
            Some(true)
        );
        let back: Payload = serde_json::from_value(stored).expect("deserializes");
        assert_eq!(back, payload);
    }
}
