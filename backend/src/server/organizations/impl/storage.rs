use chrono::{DateTime, Utc};
use semver::Version;
use sqlx::Row;
use sqlx::postgres::PgRow;
use strum::IntoEnumIterator;
use uuid::Uuid;

use crate::server::license::types::LicenseKeyType;
use crate::server::{
    billing::types::base::BillingPlan,
    organizations::r#impl::{
        base::{Organization, OrganizationBase},
        intent::SignupIntent,
    },
    setup::types::SetupItemDiscriminants,
    shared::{
        entities::EntityDiscriminants,
        product_area::ProductArea,
        storage::traits::{Entity, SqlValue, Storable},
        types::metadata::HasId,
    },
};

impl Storable for Organization {
    const HAS_SCD2: bool = false;

    fn set_updated_at(&mut self, time: DateTime<Utc>) {
        self.updated_at = time;
    }
    type BaseData = OrganizationBase;

    fn table_name() -> &'static str {
        "organizations"
    }

    fn new(base: Self::BaseData) -> Self {
        let now = crate::server::shared::clock::now();

        Self {
            id: Uuid::new_v4(),
            created_at: now,
            updated_at: now,
            base,
        }
    }

    fn get_base(&self) -> Self::BaseData {
        self.base.clone()
    }

    fn to_params(&self) -> Result<(Vec<&'static str>, Vec<SqlValue>), anyhow::Error> {
        let Self {
            id,
            created_at,
            updated_at,
            base:
                Self::BaseData {
                    name,
                    stripe_customer_id,
                    plan,
                    plan_status,
                    setup,
                    has_payment_method,
                    bills_by_invoice,
                    trial_end_date,
                    last_paused_at,
                    trial_extended_used,
                    last_downgrade_at,
                    last_downgrade_from_plan,
                    last_discount_at,
                    discount_save_offer_percent_off,
                    discount_save_offer_active_until,
                    next_renewal_at,
                    license_entitlement,
                    license_entitlement_at,
                    notifications,
                    use_case,
                    use_case_other,
                    intents,
                    intent_other,
                    license_paid_through,
                    license_checkin_at,
                    license_key_version,
                    license_key_issued_at,
                    license_key_type,
                    license_server_version,
                    license_unpaid_from,
                    // Computed on read from the license fields above, so it has no
                    // column and nothing to write. Named rather than swallowed
                    // by a `..` rest pattern: this destructuring is what forces
                    // a decision about every new field, and a rest pattern
                    // would silently drop the next one.
                    air_gapped_key_current_until: _,
                },
        } = self.clone();

        Ok((
            vec![
                "id",
                "created_at",
                "updated_at",
                "name",
                "stripe_customer_id",
                "plan",
                "plan_status",
                "setup",
                "has_payment_method",
                "bills_by_invoice",
                "trial_end_date",
                "last_paused_at",
                "trial_extended_used",
                "last_downgrade_at",
                "last_downgrade_from_plan",
                "last_discount_at",
                "discount_save_offer_percent_off",
                "discount_save_offer_active_until",
                "next_renewal_at",
                "license_entitlement",
                "license_entitlement_at",
                "notifications",
                "use_case",
                "use_case_other",
                "intents",
                "intent_other",
                "license_paid_through",
                "license_checkin_at",
                "license_key_version",
                "license_key_issued_at",
                "license_key_type",
                "license_server_version",
                "license_unpaid_from",
            ],
            vec![
                SqlValue::Uuid(id),
                SqlValue::Timestamp(created_at),
                SqlValue::Timestamp(updated_at),
                SqlValue::String(name),
                SqlValue::OptionalString(stripe_customer_id),
                SqlValue::OptionBillingPlan(Some(plan)),
                SqlValue::OptionalString(plan_status.map(|s| s.to_string())),
                SqlValue::SetupItems(setup),
                SqlValue::Bool(has_payment_method),
                SqlValue::Bool(bills_by_invoice),
                SqlValue::OptionTimestamp(trial_end_date),
                SqlValue::OptionTimestamp(last_paused_at),
                SqlValue::Bool(trial_extended_used),
                SqlValue::OptionTimestamp(last_downgrade_at),
                SqlValue::OptionBillingPlan(last_downgrade_from_plan),
                SqlValue::OptionTimestamp(last_discount_at),
                SqlValue::OptionalI64(discount_save_offer_percent_off),
                SqlValue::OptionTimestamp(discount_save_offer_active_until),
                SqlValue::OptionTimestamp(next_renewal_at),
                SqlValue::OptionalString(license_entitlement),
                SqlValue::OptionTimestamp(license_entitlement_at),
                SqlValue::OrgNotifications(notifications),
                SqlValue::OptionalString(Some(
                    serde_json::to_value(use_case)
                        .ok()
                        .and_then(|v| v.as_str().map(String::from))
                        .unwrap_or_else(|| "other".to_string()),
                )),
                SqlValue::OptionalString(use_case_other),
                SqlValue::OptionalStringArray(
                    intents.map(|intents| intents.iter().map(|i| i.id().to_string()).collect()),
                ),
                SqlValue::OptionalString(intent_other),
                SqlValue::OptionTimestamp(license_paid_through),
                SqlValue::OptionTimestamp(license_checkin_at),
                SqlValue::I64(license_key_version),
                SqlValue::OptionTimestamp(license_key_issued_at),
                SqlValue::OptionalString(license_key_type.map(|t| t.to_string())),
                SqlValue::OptionalString(license_server_version.map(|v| v.to_string())),
                SqlValue::OptionTimestamp(license_unpaid_from),
            ],
        ))
    }

    fn from_row(row: &PgRow) -> Result<Self, anyhow::Error> {
        let plan: BillingPlan = serde_json::from_value(row.get::<serde_json::Value, _>("plan"))
            .map_err(|e| anyhow::anyhow!("Failed to deserialize plan: {}", e))?;

        // Values no item type or alias matches are dropped, so the next write stores the cleaned
        // list.
        let raw: Vec<serde_json::Value> =
            serde_json::from_value(row.get::<serde_json::Value, _>("setup"))
                .map_err(|e| anyhow::anyhow!("Failed to deserialize setup: {}", e))?;
        let setup = SetupItemDiscriminants::parse_recorded(raw);

        let last_downgrade_from_plan: Option<BillingPlan> = row
            .try_get::<Option<serde_json::Value>, _>("last_downgrade_from_plan")
            .unwrap_or(None)
            .and_then(|v| serde_json::from_value(v).ok());

        let mut organization = Organization {
            id: row.get("id"),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
            base: OrganizationBase {
                name: row.get("name"),
                stripe_customer_id: row.get("stripe_customer_id"),
                plan,
                plan_status: row
                    .try_get::<Option<String>, _>("plan_status")
                    .ok()
                    .flatten()
                    .and_then(|s| s.parse().ok()),
                setup,
                has_payment_method: row.get("has_payment_method"),
                bills_by_invoice: row.try_get("bills_by_invoice").unwrap_or(false),
                trial_end_date: row.get("trial_end_date"),
                last_paused_at: row.try_get("last_paused_at").unwrap_or(None),
                trial_extended_used: row.try_get("trial_extended_used").unwrap_or(false),
                last_downgrade_at: row.try_get("last_downgrade_at").unwrap_or(None),
                last_downgrade_from_plan,
                last_discount_at: row.try_get("last_discount_at").unwrap_or(None),
                discount_save_offer_percent_off: row
                    .try_get("discount_save_offer_percent_off")
                    .unwrap_or(None),
                discount_save_offer_active_until: row
                    .try_get("discount_save_offer_active_until")
                    .unwrap_or(None),
                next_renewal_at: row.try_get("next_renewal_at").unwrap_or(None),
                license_entitlement: row.try_get("license_entitlement").unwrap_or(None),
                license_entitlement_at: row.try_get("license_entitlement_at").unwrap_or(None),
                notifications: row
                    .try_get::<serde_json::Value, _>("notifications")
                    .ok()
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or_default(),
                use_case: row
                    .try_get::<Option<String>, _>("use_case")
                    .ok()
                    .flatten()
                    .and_then(|s| serde_json::from_value(serde_json::json!(s)).ok())
                    .unwrap_or_default(),
                use_case_other: row.try_get("use_case_other").unwrap_or(None),
                // An intent this build no longer knows is dropped rather than failing the read.
                // NULL stays `None`: the org was never asked.
                intents: row
                    .try_get::<Option<Vec<String>>, _>("intents")
                    .unwrap_or(None)
                    .map(|names| {
                        names
                            .iter()
                            .filter_map(|name| {
                                SignupIntent::iter().find(|i| i.id() == name.as_str())
                            })
                            .collect()
                    }),
                intent_other: row.try_get("intent_other").unwrap_or(None),
                license_paid_through: row.try_get("license_paid_through").unwrap_or(None),
                license_checkin_at: row.try_get("license_checkin_at").unwrap_or(None),
                license_key_version: row.try_get("license_key_version").unwrap_or(0),
                license_key_issued_at: row.try_get("license_key_issued_at").unwrap_or(None),
                license_key_type: row
                    .try_get::<Option<String>, _>("license_key_type")
                    .ok()
                    .flatten()
                    .and_then(|s| s.parse::<LicenseKeyType>().ok()),
                // Written only from a parsed `Version`, so a value that fails
                // to parse back is treated as never reported.
                license_server_version: row
                    .try_get::<Option<String>, _>("license_server_version")
                    .ok()
                    .flatten()
                    .and_then(|s| Version::parse(&s).ok()),
                license_unpaid_from: row.try_get("license_unpaid_from").unwrap_or(None),
                // Derived from the license fields above, never read from a column:
                // `to_params` does not write it. Filled in below, because the
                // rule lives on `Organization` rather than being copied here.
                air_gapped_key_current_until: None,
            },
        };
        organization.base.air_gapped_key_current_until =
            organization.air_gapped_key_current_until();
        Ok(organization)
    }
}

impl Entity for Organization {
    fn id(&self) -> Uuid {
        self.id
    }

    fn created_at(&self) -> DateTime<Utc> {
        self.created_at
    }

    fn set_id(&mut self, id: Uuid) {
        self.id = id;
    }

    fn set_created_at(&mut self, time: DateTime<Utc>) {
        self.created_at = time;
    }

    const ENTITY_TYPE: EntityDiscriminants = EntityDiscriminants::Organization;

    const ENTITY_NAME_SINGULAR: &'static str = "Organization";
    const ENTITY_NAME_PLURAL: &'static str = "Organizations";
    const ENTITY_DESCRIPTION: &'static str = "Manage organization settings.";

    fn product_area() -> ProductArea {
        ProductArea::Platform
    }

    fn site_id(&self) -> Option<Uuid> {
        None
    }

    fn organization_id(&self) -> Option<Uuid> {
        None
    }

    fn updated_at(&self) -> DateTime<Utc> {
        self.updated_at
    }
}
