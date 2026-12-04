//! Reading and writing a provenanced pair as two columns.
//!
//! Separate from `shared::attribution` so the domain types carry no sqlx dependency â `name.rs`
//! never had one either. What this adds is the pairing: a column name and its value are handed out
//! together, so the positional vectors in a `to_params` cannot be edited apart.

use anyhow::Result;
use serde_json::Value as JsonValue;
use sqlx::{Row, postgres::PgRow};

use crate::server::shared::attribution::{AttributeSource, AttributeValue, Attributed};
use crate::server::shared::storage::traits::SqlValue;

/// A provenanced value that knows how it sits in a column.
///
/// One impl per underlying representation rather than a blanket one: the value column's type is a
/// property of the value, and a `MacAddress` does not round-trip through the same `SqlValue` as a
/// `String`.
pub trait AttributeColumn: AttributeValue {
    /// The value half, as it binds. `None` writes SQL `NULL`.
    fn value_param(value: Option<&Self>) -> SqlValue;
    /// The value half, read back. `Ok(None)` for a `NULL` column.
    fn read_value(row: &PgRow) -> Result<Option<Self>>;
}

/// The two columns this pair occupies, and the two values that fill them, in the same order.
///
/// Handed out together so a `to_params` cannot name a column and bind somebody else's value to it.
pub fn optional_params<T: AttributeColumn>(slot: &Option<Attributed<T>>) -> [SqlValue; 2] {
    match slot {
        Some(carrier) if !carrier.value().is_blank() => present_params(carrier),
        // The value is `NULL`, so its source says nothing. `Unspecified` rather than a source we
        // would have to invent: there is no value here to have come from anywhere. A blank value
        // lands here too: `read_optional` reads one back as `None`, so storing it would only
        // leave a value in the column that SQL-side sorts and lookups still see.
        _ => [
            T::value_param(None),
            SqlValue::AttributeSource(AttributeSource::Unspecified),
        ],
    }
}

/// The same, for a pair that is always present.
pub fn present_params<T: AttributeColumn>(carrier: &Attributed<T>) -> [SqlValue; 2] {
    [
        T::value_param(Some(carrier.value())),
        SqlValue::AttributeSource(carrier.source()),
    ]
}

/// Read a pair back. A `NULL` value reads as `None` whatever its source column holds.
pub fn read_optional<T: AttributeColumn>(row: &PgRow) -> Result<Option<Attributed<T>>> {
    let Some(value) = T::read_value(row)? else {
        return Ok(None);
    };
    if value.is_blank() {
        return Ok(None);
    }
    Ok(Some(Attributed::new(
        value,
        read_source(row, T::SOURCE_KEY)?,
    )))
}

/// Read a pair whose value column is `NOT NULL`. An absent value is a real error here, unlike an
/// optional attribute where it simply means the field is unset.
pub fn read_required<T: AttributeColumn>(row: &PgRow) -> Result<Attributed<T>> {
    let value = T::read_value(row)?
        .ok_or_else(|| anyhow::anyhow!("{} is required but was NULL", T::VALUE_KEY))?;
    Ok(Attributed::new(value, read_source(row, T::SOURCE_KEY)?))
}

/// The source half.
///
/// Unrecognised identifiers degrade to `Unspecified` inside `AttributeSource`'s own `Deserialize`,
/// so a rung a newer binary wrote costs the row its provenance and not its existence. Only a value
/// that is not a source at all reaches the error path here.
pub fn read_source(row: &PgRow, column: &str) -> Result<AttributeSource> {
    let raw: JsonValue = row.try_get(column)?;
    Ok(serde_json::from_value(raw)?)
}

/// String-backed values â the eleven host attributes.
macro_rules! impl_string_attribute_column {
    ($($t:ty),* $(,)?) => {
        $(
            impl AttributeColumn for $t {
                fn value_param(value: Option<&Self>) -> SqlValue {
                    SqlValue::OptionalString(value.map(|v| v.0.clone()))
                }

                fn read_value(row: &PgRow) -> Result<Option<Self>> {
                    Ok(row
                        .try_get::<Option<String>, _>(Self::VALUE_KEY)?
                        .map(Self))
                }
            }
        )*
    };
}

use crate::server::hosts::r#impl::attributes::{
    HostAssetTagValue, HostChassisIdValue, HostFirmwareRevisionValue, HostHostnameValue,
    HostManagementUrlValue, HostManufacturerValue, HostModelValue, HostSerialNumberValue,
    HostSoftwareRevisionValue, HostSysContactValue, HostSysDescrValue, HostSysLocationValue,
    HostSysNameValue, HostSysObjectIdValue,
};

impl_string_attribute_column!(
    HostHostnameValue,
    HostSysDescrValue,
    HostSysObjectIdValue,
    HostSysLocationValue,
    HostSysContactValue,
    HostManagementUrlValue,
    HostChassisIdValue,
    HostSysNameValue,
    HostManufacturerValue,
    HostModelValue,
    HostSerialNumberValue,
    HostAssetTagValue,
    HostFirmwareRevisionValue,
    HostSoftwareRevisionValue,
);

use crate::server::subnets::r#impl::base::{SubnetNameValue, SubnetTypeValue};
use crate::server::vlans::r#impl::base::VlanNameValue;

impl_string_attribute_column!(VlanNameValue, SubnetNameValue);

impl AttributeColumn for SubnetTypeValue {
    /// `subnet_type` is `TEXT NOT NULL` holding the type's id (`"Lan"`), as it always has.
    fn value_param(value: Option<&Self>) -> SqlValue {
        use crate::server::shared::types::metadata::HasId;
        SqlValue::String(value.map(|v| v.0).unwrap_or_default().id().to_string())
    }

    fn read_value(row: &PgRow) -> Result<Option<Self>> {
        use std::str::FromStr;
        let raw: String = row.try_get(Self::VALUE_KEY)?;
        Ok(Some(Self(
            crate::server::subnets::r#impl::types::SubnetType::from_str(&raw)?,
        )))
    }
}

use crate::server::hosts::r#impl::name::HostNameValue;

impl AttributeColumn for HostNameValue {
    /// `name` is `TEXT NOT NULL`, so an absent name is the empty string rather than `NULL` â the
    /// column carries `ORDER BY` and the free-text host search and has always been non-null.
    fn value_param(value: Option<&Self>) -> SqlValue {
        SqlValue::String(value.map(|v| v.as_str().into_owned()).unwrap_or_default())
    }

    fn read_value(row: &PgRow) -> Result<Option<Self>> {
        Ok(Some(Self::Text(row.try_get::<String, _>(Self::VALUE_KEY)?)))
    }
}

use crate::server::ip_addresses::r#impl::base::MacEvidenceValue;

impl AttributeColumn for MacEvidenceValue {
    fn value_param(value: Option<&Self>) -> SqlValue {
        SqlValue::OptionalMacAddress(value.map(|v| v.0))
    }

    fn read_value(row: &PgRow) -> Result<Option<Self>> {
        Ok(row
            .try_get::<Option<mac_address::MacAddress>, _>(Self::VALUE_KEY)?
            .map(Self))
    }
}

use crate::server::hosts::r#impl::attributes::HostOsValue;

impl AttributeColumn for HostOsValue {
    fn value_param(value: Option<&Self>) -> SqlValue {
        SqlValue::OptionalHostOs(value.map(|v| v.0.clone()))
    }

    /// `jsonb`, read as JSON and decoded into the struct. A row this binary cannot decode (a family
    /// a newer server wrote) reads as no OS rather than failing the host.
    fn read_value(row: &PgRow) -> Result<Option<Self>> {
        let raw: Option<serde_json::Value> = row.try_get(Self::VALUE_KEY)?;
        Ok(raw.and_then(|v| serde_json::from_value(v).ok()).map(Self))
    }
}

use crate::server::hosts::r#impl::attributes::HostMatchedDeviceTypeValue;

impl AttributeColumn for HostMatchedDeviceTypeValue {
    /// `text` holding the device type's id (`"Nas"`), as `subnet_type` holds its type's.
    fn value_param(value: Option<&Self>) -> SqlValue {
        use crate::server::shared::types::metadata::HasId;
        SqlValue::OptionalString(value.map(|v| v.0.id().to_string()))
    }

    /// An id this binary does not know (a type a newer server wrote) reads as `Unidentified`, which
    /// is blank, so the host keeps no matched type rather than failing to load.
    fn read_value(row: &PgRow) -> Result<Option<Self>> {
        let raw: Option<String> = row.try_get(Self::VALUE_KEY)?;
        Ok(raw
            .and_then(|id| serde_json::from_value(serde_json::Value::String(id)).ok())
            .map(Self))
    }
}

use crate::server::interfaces::r#impl::base::FdbMacsValue;

impl AttributeColumn for FdbMacsValue {
    fn value_param(value: Option<&Self>) -> SqlValue {
        SqlValue::OptionalFdbMacs(value.map(|v| v.0.clone()))
    }

    /// `jsonb` holding an array of MAC strings. A value this binary cannot decode reads as no
    /// learned MACs rather than failing the interface.
    fn read_value(row: &PgRow) -> Result<Option<Self>> {
        let raw: Option<serde_json::Value> = row.try_get(Self::VALUE_KEY)?;
        Ok(raw.and_then(|v| serde_json::from_value(v).ok()).map(Self))
    }
}

use crate::server::subnets::r#impl::base::SubnetCidrValue;

impl AttributeColumn for SubnetCidrValue {
    fn value_param(value: Option<&Self>) -> SqlValue {
        // `cidr` is `NOT NULL`, and `SubnetBase.cidr` is not optional, so this is only ever
        // reached with a value.
        SqlValue::IpCidr(value.expect("a subnet's CIDR is required").0)
    }

    /// The column is `text` holding the JSON form, which is how `SqlValue::IpCidr` binds it â
    /// not a Postgres `cidr`, so this decodes the string rather than asking sqlx for an `IpCidr`.
    fn read_value(row: &PgRow) -> Result<Option<Self>> {
        let raw: String = row.try_get(Self::VALUE_KEY)?;
        Ok(Some(Self(serde_json::from_str(&raw)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::ip_addresses::r#impl::base::MacEvidence;

    /// A blank value is written exactly as an absent one, so the column holds nothing that
    /// SQL-side sorts and MAC lookups would still see after `read_optional` has discarded it.
    #[test]
    fn a_blank_value_is_written_as_null() {
        let zero = MacEvidence::new(
            MacEvidenceValue(mac_address::MacAddress::new([0; 6])),
            AttributeSource::ArpReply,
        );

        assert!(matches!(
            optional_params(&Some(zero)),
            [
                SqlValue::OptionalMacAddress(None),
                SqlValue::AttributeSource(AttributeSource::Unspecified)
            ]
        ));
    }
}

use crate::server::hosts::r#impl::attributes::HostSpanningTreeValue;

impl AttributeColumn for HostSpanningTreeValue {
    fn value_param(value: Option<&Self>) -> SqlValue {
        SqlValue::OptionalSpanningTree(value.map(|v| v.0.clone()))
    }

    /// `jsonb`, decoded into the struct. A value this binary cannot decode reads as no spanning
    /// tree rather than failing the host.
    fn read_value(row: &PgRow) -> Result<Option<Self>> {
        let raw: Option<serde_json::Value> = row.try_get(Self::VALUE_KEY)?;
        Ok(raw.and_then(|v| serde_json::from_value(v).ok()).map(Self))
    }
}
