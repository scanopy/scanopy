use std::str::FromStr;

use email_address::EmailAddress;

use sqlx::{Row, postgres::PgRow};

use crate::server::{
    shared::storage::traits::{SqlValue, Storable},
    terms_acceptances::r#impl::base::{
        TermsAcceptance, TermsAcceptanceBase, TermsAcceptanceMethod,
        TermsAcceptanceMethodDiscriminants,
    },
};

impl Storable for TermsAcceptance {
    const HAS_SCD2: bool = false;

    /// No `updated_at` column: a row is never updated.
    fn set_updated_at(&mut self, _time: chrono::DateTime<chrono::Utc>) {}
    type BaseData = TermsAcceptanceBase;

    fn table_name() -> &'static str {
        "terms_acceptances"
    }

    fn new(base: Self::BaseData) -> Self {
        TermsAcceptance::new(base)
    }

    fn get_base(&self) -> Self::BaseData {
        self.base.clone()
    }

    fn to_params(&self) -> Result<(Vec<&'static str>, Vec<SqlValue>), anyhow::Error> {
        Ok((
            vec![
                "id",
                "created_at",
                "user_id",
                "organization_id",
                "email",
                "organization_name",
                "terms_version",
                "ip_address",
                "method",
                "oidc_provider",
                "user_deleted_at",
            ],
            vec![
                SqlValue::Uuid(self.id),
                SqlValue::Timestamp(self.created_at),
                SqlValue::OptionalUuid(self.base.user_id),
                SqlValue::OptionalUuid(self.base.organization_id),
                SqlValue::Email(self.base.email.clone()),
                SqlValue::String(self.base.organization_name.clone()),
                SqlValue::OptionDate(Some(self.base.terms_version)),
                SqlValue::IpAddr(self.base.ip_address),
                SqlValue::TermsAcceptanceMethod((&self.base.method).into()),
                SqlValue::OptionalString(self.base.method.oidc_provider().map(str::to_string)),
                SqlValue::OptionTimestamp(self.base.user_deleted_at),
            ],
        ))
    }

    fn from_row(row: &PgRow) -> Result<Self, anyhow::Error> {
        let ip_address: ipnetwork::IpNetwork = row.try_get("ip_address")?;
        let method: String = row.try_get("method")?;
        Ok(TermsAcceptance {
            id: row.try_get("id")?,
            created_at: row.try_get("created_at")?,
            base: TermsAcceptanceBase {
                user_id: row.try_get("user_id")?,
                organization_id: row.try_get("organization_id")?,
                email: EmailAddress::from_str(&row.try_get::<String, _>("email")?)?,
                organization_name: row.try_get("organization_name")?,
                terms_version: row.try_get("terms_version")?,
                ip_address: ip_address.ip(),
                method: TermsAcceptanceMethod::from_columns(
                    TermsAcceptanceMethodDiscriminants::from_str(&method)?,
                    row.try_get("oidc_provider")?,
                )?,
                user_deleted_at: row.try_get("user_deleted_at")?,
            },
        })
    }
}
