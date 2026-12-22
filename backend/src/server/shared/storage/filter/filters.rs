//! Column qualification, pagination, joins, and the core entity/column/timestamp/tag filter builders.
use super::search::{self, RowScope};
use super::*;
use crate::server::shared::storage::traits::Entity;
use crate::server::shared::types::entities::EntitySourceDiscriminants;
use crate::server::shared::types::metadata::HasId;
use strum::IntoEnumIterator;

impl<T: Storable> StorableFilter<T> {
    /// Qualify a column name with the table name.
    pub(crate) fn qualify_column(&self, column: &str) -> String {
        format!("{}.{}", T::table_name(), column)
    }

    /// Set the maximum number of results to return.
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit_value = Some(limit);
        self
    }

    /// Set the number of results to skip.
    pub fn offset(mut self, offset: u32) -> Self {
        self.offset_value = Some(offset);
        self
    }

    /// Get the limit value, if set.
    pub fn get_limit(&self) -> Option<u32> {
        self.limit_value
    }

    /// Get the offset value, if set.
    pub fn get_offset(&self) -> Option<u32> {
        self.offset_value
    }

    /// Generate LIMIT clause if limit is set.
    pub fn to_limit_clause(&self) -> String {
        match self.limit_value {
            Some(limit) => format!("LIMIT {}", limit),
            None => String::new(),
        }
    }

    /// Generate OFFSET clause if offset is set.
    pub fn to_offset_clause(&self) -> String {
        match self.offset_value {
            Some(offset) if offset > 0 => format!("OFFSET {}", offset),
            _ => String::new(),
        }
    }

    /// Generate combined LIMIT and OFFSET clause.
    pub fn to_pagination_clause(&self) -> String {
        let mut parts = Vec::new();
        if let Some(limit) = self.limit_value {
            parts.push(format!("LIMIT {}", limit));
        }
        if let Some(offset) = self.offset_value
            && offset > 0
        {
            parts.push(format!("OFFSET {}", offset));
        }
        parts.join(" ")
    }

    /// Add a JOIN clause to the filter.
    /// Example: `filter.join("LEFT JOIN services AS s ON hosts.service_id = s.id")`
    pub fn join(mut self, join_clause: &str) -> Self {
        self.joins.push(join_clause.to_string());
        self
    }

    /// Generate the combined JOIN clause string.
    pub fn to_join_clause(&self) -> String {
        self.joins.join(" ")
    }

    /// Returns true if this filter has any JOIN clauses.
    pub fn has_joins(&self) -> bool {
        !self.joins.is_empty()
    }

    pub fn entity_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    pub fn entity_ids(mut self, ids: &[Uuid]) -> Self {
        if ids.is_empty() {
            // Empty IN clause should match nothing
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("id");
        self.push_any(&col, SqlValue::UuidArray(ids.to_vec()));

        self
    }

    pub fn site_ids(mut self, ids: &[Uuid]) -> Self {
        if ids.is_empty() {
            // Empty IN clause should match nothing
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("site_id");
        self.push_any(&col, SqlValue::UuidArray(ids.to_vec()));

        self
    }

    pub fn user_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("user_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    pub fn user_ids(mut self, ids: &[Uuid]) -> Self {
        if ids.is_empty() {
            // Empty IN clause should match nothing
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("user_id");
        self.push_any(&col, SqlValue::UuidArray(ids.to_vec()));

        self
    }

    /// SCD2 current-state filter: only live rows (`valid_to IS NULL`).
    /// Used by the topology read path and reconciliation natural-key
    /// matching to ignore closed historical copies.
    pub fn live(mut self) -> Self {
        let col = self.qualify_column("valid_to");
        self.conditions.push(format!("{} IS NULL", col));
        self
    }

    /// SCD2 as-of filter: rows that were live at timestamp `t`.
    /// Used by snapshot-view consumers to read historical state.
    pub fn as_of(mut self, t: chrono::DateTime<chrono::Utc>) -> Self {
        let valid_from = self.qualify_column("valid_from");
        let valid_to = self.qualify_column("valid_to");
        let from_idx = self.values.len() + 1;
        let to_idx = self.values.len() + 2;
        self.conditions.push(format!(
            "{vf} <= ${fi} AND ({vt} IS NULL OR {vt} > ${ti})",
            vf = valid_from,
            vt = valid_to,
            fi = from_idx,
            ti = to_idx,
        ));
        self.values.push(SqlValue::Timestamp(t));
        self.values.push(SqlValue::Timestamp(t));
        self
    }

    /// SCD2 read-path filter: `as_of(t)` when a snapshot timestamp is supplied,
    /// otherwise current-state `live()`. Frontend-facing GETs use this so they
    /// hide closed historical copies by default and read snapshot-pinned state
    /// when `at` is set.
    pub fn live_or_as_of(self, at: Option<chrono::DateTime<chrono::Utc>>) -> Self {
        match at {
            Some(t) => self.as_of(t),
            None => self.live(),
        }
    }

    /// Lineage filter for "all closed copies tracking back to this live id."
    /// Used to walk version history of a single logical entity.
    pub fn lineage_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("lineage_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    /// Filter to closed copies stamped by a specific snapshot. Snapshot views
    /// read these directly: the closed copies have distinct ids from their
    /// live counterparts and survive live-row deletion.
    pub fn snapshot_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("snapshot_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    /// Match rows whose `id` or `lineage_id` is in the supplied set. Used by
    /// the as-of tag-name resolver: when a tag was close-and-cloned, the live
    /// id and the closed id both refer to the same logical tag — a single
    /// `id IN (...)` check would miss the closed copies. The OR-join keeps the
    /// caller's id list compact (no need to expand into the lineage set first).
    pub fn id_or_lineage_in(mut self, ids: &[Uuid]) -> Self {
        if ids.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }
        let id_col = self.qualify_column("id");
        let lineage_col = self.qualify_column("lineage_id");
        let id_idx = self.values.len() + 1;
        let lineage_idx = self.values.len() + 2;
        self.conditions.push(format!(
            "({} = ANY(${}) OR {} = ANY(${}))",
            id_col, id_idx, lineage_col, lineage_idx
        ));
        self.values.push(SqlValue::UuidArray(ids.to_vec()));
        self.values.push(SqlValue::UuidArray(ids.to_vec()));
        self
    }

    /// Filter snapshots / similar timestamped rows by `taken_at < t`. Used by
    /// the daily retention task to identify rows past the retention window.
    pub fn taken_at_lt(mut self, t: DateTime<Utc>) -> Self {
        let col = self.qualify_column("taken_at");
        self.conditions
            .push(format!("{} < ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Timestamp(t));
        self
    }

    pub fn host_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("host_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    pub fn subnet_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("subnet_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    pub fn mac_address(mut self, mac: &MacAddress) -> Self {
        let col = self.qualify_column("mac_address");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::MacAddress(*mac));
        self
    }

    /// Rows whose MAC is one of these, for looking a device up by identity across a site.
    ///
    /// An empty list matches nothing rather than everything: the caller asked for the rows bearing
    /// a specific set of addresses, and a set with nothing in it is answered by no rows. Dropping
    /// the condition instead would silently widen the query to the whole table — the same trap
    /// `search` guards at `:331`.
    pub fn mac_address_in(mut self, macs: &[MacAddress]) -> Self {
        if macs.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }
        let col = self.qualify_column("mac_address");
        self.conditions
            .push(format!("{} = ANY(${})", col, self.values.len() + 1));
        self.values.push(SqlValue::MacAddressArray(macs.to_vec()));
        self
    }

    pub fn password_reset_token(mut self, token: &str) -> Self {
        let col = self.qualify_column("password_reset_token");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::String(token.to_string()));
        self
    }

    pub fn email_verification_token(mut self, token: &str) -> Self {
        let col = self.qualify_column("email_verification_token");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::String(token.to_string()));
        self
    }

    pub fn email_unsubscribe_token(mut self, token: &Uuid) -> Self {
        let col = self.qualify_column("email_unsubscribe_token");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*token));
        self
    }

    pub fn name(mut self, name: String) -> Self {
        let col = self.qualify_column("name");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::String(name));
        self
    }

    /// Case-insensitive free-text search of live rows across `T`'s searchable fields. See
    /// [`text_search_in`](Self::text_search_in).
    pub fn text_search(self, query: &str) -> Self
    where
        T: Entity,
    {
        self.text_search_in(query, RowScope::Live)
    }

    /// Case-insensitive free-text search across `T`'s searchable fields (`search::fragments`),
    /// reading related rows in `scope`.
    ///
    /// The fragments are OR'd together and each placeholder is replaced with the one bound
    /// `%pattern%` parameter, so a multi-field search costs a single bind. LIKE wildcards typed
    /// by the user are escaped: searching `100%` looks for that literal string rather than
    /// matching every row.
    ///
    /// Matches nothing when the query is blank or the entity has no searchable field. Falling
    /// through to "no condition" would answer an unsupported search with the entire table, which
    /// reads as success.
    pub fn text_search_in(mut self, query: &str, scope: RowScope) -> Self
    where
        T: Entity,
    {
        let predicates = search::fragments(T::ENTITY_TYPE, scope);
        let trimmed = query.trim();

        if predicates.is_empty() || trimmed.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let param = format!("${}", self.values.len() + 1);
        let clauses: Vec<String> = predicates
            .iter()
            .map(|p| p.replace(search::PATTERN, &param))
            .collect();

        self.conditions.push(format!("({})", clauses.join(" OR ")));
        self.values
            .push(SqlValue::String(format!("%{}%", escape_like(trimmed))));
        self
    }

    pub fn service_definition_not_in(mut self, definitions: &[String]) -> Self {
        if definitions.is_empty() {
            return self;
        }
        let col = self.qualify_column("service_definition");
        self.conditions
            .push(format!("{} <> ALL(${})", col, self.values.len() + 1));
        self.values
            .push(SqlValue::StringArray(definitions.to_vec()));
        self
    }

    pub fn dependency_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("dependency_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    pub fn dependency_ids(mut self, ids: &[Uuid]) -> Self {
        if ids.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("dependency_id");
        self.push_any(&col, SqlValue::UuidArray(ids.to_vec()));

        self
    }

    pub fn binding_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("binding_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    pub fn host_ids(mut self, ids: &[Uuid]) -> Self {
        if ids.is_empty() {
            // Empty IN clause should match nothing
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("host_id");
        self.push_any(&col, SqlValue::UuidArray(ids.to_vec()));

        self
    }

    pub fn api_key(mut self, api_key: String) -> Self {
        let col = self.qualify_column("key");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::String(api_key));
        self
    }

    /// Filter by a value within a JSONB column. E.g. `json_field_eq("credential_type", "type", "Snmp")`
    /// generates `credential_type->>'type' = $N`.
    pub fn json_field_eq(mut self, column: &str, key: &str, value: &str) -> Self {
        let col = self.qualify_column(column);
        self.conditions
            .push(format!("{}->>'{}' = ${}", col, key, self.values.len() + 1));
        self.values.push(SqlValue::String(value.to_string()));
        self
    }

    pub fn scheduled_discovery(mut self) -> Self {
        self.conditions
            .push("run_type->>'type' = 'Scheduled'".to_string());
        self.conditions
            .push("(run_type->>'enabled')::boolean = true".to_string());
        self
    }

    pub fn historical_discovery(mut self) -> Self {
        self.conditions
            .push("run_type->>'type' = 'Historical'".to_string());
        self
    }

    /// The historical row recording one completed session.
    ///
    /// Keyed on the session id inside the recorded payload because that is the only identifier the
    /// row and the completion event share — the row's own id is minted at write time. Used to add
    /// to a finished scan's warning list from a subscriber that necessarily runs after the row was
    /// written.
    pub fn historical_session(mut self, session_id: Uuid) -> Self {
        self.conditions
            .push("run_type->>'type' = 'Historical'".to_string());
        self.conditions.push(format!(
            "run_type->'results'->>'session_id' = ${}",
            self.values.len() + 1
        ));
        self.values.push(SqlValue::String(session_id.to_string()));
        self
    }

    pub fn exclude_historical(mut self) -> Self {
        self.conditions
            .push("run_type->>'type' != 'Historical'".to_string());
        self
    }

    /// Transient one-shot rescan rows only.
    pub fn rescan_discovery(mut self) -> Self {
        self.conditions
            .push("discovery_type->>'type' = 'Rescan'".to_string());
        self
    }

    /// Exclude historical rows produced by a rescan. The marker survives the
    /// transient parent's deletion because the historical row keeps the
    /// session's `discovery_type`.
    pub fn exclude_rescans(mut self) -> Self {
        self.conditions
            .push("discovery_type->>'type' != 'Rescan'".to_string());
        self
    }

    /// Historical runs that completed, leaving out failed and cancelled ones.
    pub fn completed_runs(mut self) -> Self {
        self.conditions
            .push("run_type->'results'->>'phase' = 'Complete'".to_string());
        self
    }

    /// Discovery *configurations* a user owns — excludes `Historical` records of
    /// past runs and transient `Targeted` rescan rows, neither of which is
    /// something anyone configured. Mirrors `RunType::is_live_config`.
    ///
    /// Prefer this over [`Self::exclude_historical`] anywhere the question is
    /// "does this daemon have discoveries the user configured": a `Targeted` row
    /// left behind by a crashed session would otherwise read as one, and at
    /// `create_default_discovery_jobs` that permanently blocks the daemon from
    /// ever getting its default discovery.
    pub fn live_configs(mut self) -> Self {
        // Two conditions, not one: a rescan's *run* type is `AdHoc`, so only its
        // discovery type marks it as transient.
        self.conditions
            .push("run_type->>'type' != 'Historical'".to_string());
        // An interface refresh has no row at all; the API refuses one, and this keeps one that
        // got written some other way out of the user's list.
        self.conditions
            .push("discovery_type->>'type' NOT IN ('Rescan', 'InterfaceRefresh')".to_string());
        self
    }

    pub fn oidc_subject(mut self, subject: String) -> Self {
        let col = self.qualify_column("oidc_subject");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::String(subject));
        let provider_col = self.qualify_column("oidc_provider");
        self.conditions
            .push(format!("{} IS NOT NULL", provider_col));
        self
    }

    pub fn email(mut self, email: &EmailAddress) -> Self {
        let col = self.qualify_column("email");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Email(email.clone()));
        self
    }

    pub fn organization_id(mut self, organization_id: &Uuid) -> Self {
        let col = self.qualify_column("organization_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*organization_id));
        self
    }

    pub fn topology_id(mut self, topology_id: &Uuid) -> Self {
        let col = self.qualify_column("topology_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*topology_id));
        self
    }

    pub fn user_permissions(mut self, permissions: &UserOrgPermissions) -> Self {
        let col = self.qualify_column("permissions");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::UserOrgPermissions(*permissions));
        self
    }

    pub fn user_permissions_in(mut self, permissions: &[UserOrgPermissions]) -> Self {
        if permissions.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }
        let col = self.qualify_column("permissions");
        // Stored as text, as `SqlValue::UserOrgPermissions` binds one.
        let names = permissions.iter().map(|p| p.as_str().to_string()).collect();
        self.push_any(&col, SqlValue::StringArray(names));
        self
    }

    pub fn expires_before(mut self, timestamp: DateTime<Utc>) -> Self {
        let col = self.qualify_column("expires_at");
        self.conditions
            .push(format!("{} < ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Timestamp(timestamp));
        self
    }

    pub fn created_before(mut self, timestamp: DateTime<Utc>) -> Self {
        let col = self.qualify_column("created_at");
        self.conditions
            .push(format!("{} < ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Timestamp(timestamp));
        self
    }

    /// Rows last seen inside the window. An open end doesn't limit.
    pub fn last_seen_window(
        self,
        after: Option<DateTime<Utc>>,
        before: Option<DateTime<Utc>>,
    ) -> Self {
        let filter = match after {
            Some(after) => self.last_seen_after(after),
            None => self,
        };
        match before {
            Some(before) => filter.last_seen_before(before),
            None => filter,
        }
    }

    pub fn last_seen_after(mut self, timestamp: DateTime<Utc>) -> Self {
        let col = self.qualify_column("last_seen_at");
        self.conditions
            .push(format!("{} >= ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Timestamp(timestamp));
        self
    }

    pub fn last_seen_before(mut self, timestamp: DateTime<Utc>) -> Self {
        let col = self.qualify_column("last_seen_at");
        self.conditions
            .push(format!("{} < ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Timestamp(timestamp));
        self
    }

    /// Users who signed in at or after `timestamp`.
    pub fn last_login_since(mut self, timestamp: DateTime<Utc>) -> Self {
        let col = self.qualify_column("last_login_at");
        self.conditions
            .push(format!("{} >= ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Timestamp(timestamp));
        self
    }

    /// Organizations whose online license key last checked in before
    /// `timestamp`. Never-checked-in rows (NULL) don't match.
    pub fn license_checkin_before(mut self, timestamp: DateTime<Utc>) -> Self {
        let col = self.qualify_column("license_checkin_at");
        self.conditions
            .push(format!("{} < ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Timestamp(timestamp));
        self
    }

    /// SQL form of the staleness verdict, evaluated per row against **its own**
    /// site's cutoff.
    ///
    /// The entity lists span every site the caller can reach and are
    /// server-paginated, so a single cutoff would be wrong (each site
    /// configures its own window) and a client-side filter would only filter
    /// the current page. `cutoffs` is `(site_id, cutoff_instant)`, resolved
    /// by the handler from each site's `stale_after_hours`.
    ///
    /// Emits one parenthesised OR-of-ANDs, in the same shape as
    /// [`Self::id_or_lineage_in`], plus the discovery-managed guard: an entity
    /// discovery never refreshes (manual, system) has a frozen `last_seen_at`
    /// and must never be reported stale. This mirrors
    /// [`DiscoveryTracked::freshness`](crate::server::shared::storage::snapshot::DiscoveryTracked::freshness)
    /// — the two must be changed together.
    ///
    /// `stale = false` inverts to "fresh or not discovery-managed". An empty
    /// `cutoffs` pushes `FALSE`, matching `id_or_lineage_in`'s precedent for an
    /// empty input rather than silently matching everything.
    pub fn stale_by_site(mut self, cutoffs: &[(Uuid, DateTime<Utc>)], stale: bool) -> Self {
        if cutoffs.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }
        let site_col = self.qualify_column("site_id");
        let seen_col = self.qualify_column("last_seen_at");
        let source_col = self.qualify_column("source");
        // Only entities discovery actually refreshes can go stale. Taken from
        // `is_from_discovery` rather than listed, so an inferred host ages out
        // here exactly as the digest says it does. The ids are static variant
        // names, so inlining them is safe.
        let managed_ids: Vec<String> = EntitySourceDiscriminants::iter()
            .filter(|s| s.is_from_discovery())
            .map(|s| format!("'{}'", s.id()))
            .collect();
        let managed = format!("{source_col}->>'type' IN ({})", managed_ids.join(", "));
        let comparison = if stale { "<" } else { ">=" };

        let mut clauses = Vec::with_capacity(cutoffs.len());
        for (site_id, cutoff) in cutoffs {
            let net_idx = self.values.len() + 1;
            let cutoff_idx = self.values.len() + 2;
            clauses.push(format!(
                "({site_col} = ${net_idx} AND {seen_col} {comparison} ${cutoff_idx})"
            ));
            self.values.push(SqlValue::Uuid(*site_id));
            self.values.push(SqlValue::Timestamp(*cutoff));
        }
        let per_site = clauses.join(" OR ");

        self.conditions.push(if stale {
            format!("({managed} AND ({per_site}))")
        } else {
            // Not stale = inside its window, or not discovery-managed at all.
            format!("(NOT ({managed}) OR ({per_site}))")
        });
        self
    }

    /// SQL form of the confirmation verdict: entities whose `source` is (`unconfirmed = true`) or
    /// is not (`false`) `Inferred`. Mirrors
    /// [`EntitySource::confirmation`](crate::server::shared::types::entities::EntitySource::confirmation)
    /// — the two must be changed together.
    pub fn unconfirmed(mut self, unconfirmed: bool) -> Self {
        let source_col = self.qualify_column("source");
        let inferred = EntitySourceDiscriminants::Inferred.id();
        let comparison = if unconfirmed { "=" } else { "<>" };
        self.conditions
            .push(format!("{source_col}->>'type' {comparison} '{inferred}'"));
        self
    }

    /// Rows whose user was deleted and cleared by `ON DELETE SET NULL` (`user_id IS NULL`).
    pub fn user_id_null(mut self) -> Self {
        let col = self.qualify_column("user_id");
        self.conditions.push(format!("{col} IS NULL"));
        self
    }

    /// Rows not yet stamped with their user's deletion (`user_deleted_at IS NULL`).
    pub fn user_deleted_at_null(mut self) -> Self {
        let col = self.qualify_column("user_deleted_at");
        self.conditions.push(format!("{col} IS NULL"));
        self
    }

    /// Rows whose user's deletion was stamped before `timestamp`.
    pub fn user_deleted_before(mut self, timestamp: DateTime<Utc>) -> Self {
        let col = self.qualify_column("user_deleted_at");
        self.conditions
            .push(format!("{} < ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Timestamp(timestamp));
        self
    }

    /// Rows a person has not dismissed (`hosts.dismissed_at IS NULL`).
    pub fn not_dismissed(mut self) -> Self {
        let col = self.qualify_column("dismissed_at");
        self.conditions.push(format!("{col} IS NULL"));
        self
    }

    /// Entities whose `source` tag is one of `sources`.
    ///
    /// `source` is JSONB, so the predicate reads the `type` tag out, as
    /// [`Self::discovery_type_in`] does. An empty selection matches nothing.
    pub fn source_type_in(mut self, sources: &[EntitySourceDiscriminants]) -> Self {
        if sources.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("source");
        let ids = sources.iter().map(|s| s.id().to_string()).collect();
        self.push_any(&format!("{col}->>'type'"), SqlValue::StringArray(ids));

        self
    }

    pub fn updated_before(mut self, timestamp: DateTime<Utc>) -> Self {
        let col = self.qualify_column("updated_at");
        self.conditions
            .push(format!("{} < ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Timestamp(timestamp));
        self
    }

    pub fn created_between(mut self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        let col = self.qualify_column("created_at");
        let start_idx = self.values.len() + 1;
        let end_idx = self.values.len() + 2;
        self.conditions
            .push(format!("{col} >= ${start_idx} AND {col} <= ${end_idx}"));
        self.values.push(SqlValue::Timestamp(start));
        self.values.push(SqlValue::Timestamp(end));
        self
    }

    pub fn updated_between(mut self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        let col = self.qualify_column("updated_at");
        let start_idx = self.values.len() + 1;
        let end_idx = self.values.len() + 2;
        self.conditions
            .push(format!("{col} >= ${start_idx} AND {col} <= ${end_idx}"));
        self.values.push(SqlValue::Timestamp(start));
        self.values.push(SqlValue::Timestamp(end));
        self
    }

    pub fn valid_to_between(mut self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        let col = self.qualify_column("valid_to");
        let start_idx = self.values.len() + 1;
        let end_idx = self.values.len() + 2;
        self.conditions
            .push(format!("{col} >= ${start_idx} AND {col} <= ${end_idx}"));
        self.values.push(SqlValue::Timestamp(start));
        self.values.push(SqlValue::Timestamp(end));
        self
    }

    pub fn last_seen_between(mut self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        let col = self.qualify_column("last_seen_at");
        let start_idx = self.values.len() + 1;
        let end_idx = self.values.len() + 2;
        self.conditions
            .push(format!("{col} >= ${start_idx} AND {col} <= ${end_idx}"));
        self.values.push(SqlValue::Timestamp(start));
        self.values.push(SqlValue::Timestamp(end));
        self
    }

    /// Generic u16 filter for any SMALLINT column.
    pub fn u16_column(mut self, column: &str, value: u16) -> Self {
        let col = self.qualify_column(column);
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::U16(value));
        self
    }

    /// Generic UUID filter for any column name.
    /// Used by relation-keyed reads to filter by a relation's column.
    pub fn uuid_column(mut self, column: &str, id: &Uuid) -> Self {
        let col = self.qualify_column(column);
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    /// Generic UUID IN filter for any column name.
    /// Used by relation-keyed reads to filter by a relation's column.
    pub fn uuids_column(mut self, column: &str, ids: &[Uuid]) -> Self {
        if ids.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column(column);
        self.push_any(&col, SqlValue::UuidArray(ids.to_vec()));

        self
    }

    /// Filter by service_id (for bindings)
    pub fn service_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("service_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    /// Filter by mode (for daemons)
    pub fn daemon_mode(mut self, mode: DaemonMode) -> Self {
        let col = self.qualify_column("mode");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::DaemonMode(mode));
        self
    }

    /// Filter by mode (for daemons)
    pub fn is_unreachable(mut self, is_unreachable: bool) -> Self {
        let col = self.qualify_column("is_unreachable");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Bool(is_unreachable));
        self
    }

    pub fn standby(mut self, standby: bool) -> Self {
        let col = self.qualify_column("standby");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Bool(standby));
        self
    }

    /// Filter by entity_type (for entity_tags junction table)
    pub fn entity_type(mut self, entity_type: &EntityDiscriminants) -> Self {
        let col = self.qualify_column("entity_type");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        // Use EntityDiscriminant to match JSON serialization used when inserting
        self.values.push(SqlValue::EntityDiscriminant(*entity_type));
        self
    }

    /// Filter by tag_id (for entity_tags junction table)
    pub fn tag_id(mut self, id: &Uuid) -> Self {
        let col = self.qualify_column("tag_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*id));
        self
    }

    /// Filter entities that hold at least one tag of every set in `sets`: each set is one tag
    /// group's filter, and the groups combine as AND.
    pub fn has_tags_from_each(self, sets: &[Vec<Uuid>], entity_type: EntityDiscriminants) -> Self {
        sets.iter()
            .fold(self, |filter, set| filter.has_any_tags(set, entity_type))
    }

    /// Filter entities that hold ANY of the specified tags now. Closed and snapshot
    /// assignments don't count: an entity moved from one Status to another no longer matches
    /// the first.
    ///
    /// Example SQL: `entities.id IN (SELECT entity_id FROM entity_tags WHERE entity_type = 'Service' AND tag_id = ANY($2))`
    pub fn has_any_tags(mut self, tag_ids: &[Uuid], entity_type: EntityDiscriminants) -> Self {
        if tag_ids.is_empty() {
            return self;
        }

        let col = self.qualify_column("id");
        let entity_type_idx = self.values.len() + 1;
        let tag_ids_idx = self.values.len() + 2;

        self.conditions.push(format!(
            "{col} IN (SELECT entity_id FROM entity_tags WHERE entity_type = ${entity_type_idx} \
             AND tag_id = ANY(${tag_ids_idx}) AND valid_to IS NULL AND snapshot_id IS NULL)"
        ));

        self.values.push(SqlValue::EntityDiscriminant(entity_type));
        self.values.push(SqlValue::UuidArray(tag_ids.to_vec()));

        self
    }

    /// Entities exposed on one of `ports`, matched through the `bindings`
    /// junction.
    ///
    /// Matches on the port number alone, so 53 finds a service whether its
    /// binding is TCP or UDP — which is what someone filtering by port means.
    ///
    /// `IN (subquery)` rather than a JOIN so a service bound to several ports is
    /// still one row: a JOIN would repeat it and inflate the paginated
    /// `COUNT(*)`.
    pub fn bound_to_port(mut self, ports: &[u16]) -> Self {
        if ports.is_empty() {
            return self;
        }

        let col = self.qualify_column("id");

        self.conditions.push(format!(
            "{} IN (SELECT b.service_id FROM bindings b \
             JOIN ports p ON b.port_id = p.id \
             WHERE b.valid_to IS NULL AND p.valid_to IS NULL \
             AND p.port_number = ANY(${}))",
            col,
            self.values.len() + 1
        ));
        self.values.push(SqlValue::I32Array(
            ports.iter().map(|port| i32::from(*port)).collect(),
        ));

        self
    }

    /// Push `expr = ANY($n)`, binding `array` as one value. One bound array keeps the statement
    /// text the same for every list length, so it prepares once per connection instead of once
    /// per length.
    ///
    /// The empty case belongs to the caller: an inclusion filter wants `FALSE`
    /// (match nothing), an optional one wants no condition at all.
    /// Widen the condition just pushed to also match the rows in `ids`. No-op when `ids` is empty.
    fn or_entity_ids(mut self, ids: &[Uuid]) -> Self {
        if ids.is_empty() {
            return self;
        }
        let Some(last) = self.conditions.pop() else {
            return self;
        };
        let col = self.qualify_column("id");
        self.conditions.push(format!(
            "({last} OR {col} = ANY(${}))",
            self.values.len() + 1
        ));
        self.values.push(SqlValue::UuidArray(ids.to_vec()));
        self
    }

    /// [`text_search`](Self::text_search), also matching the rows in `ids`: the rows whose value
    /// for the text is worked out when read (a host's network tier), which no column holds.
    pub fn text_search_or_ids(self, query: &str, ids: &[Uuid]) -> Self
    where
        T: Entity,
    {
        if query.trim().is_empty() {
            return self.text_search(query);
        }
        self.text_search(query).or_entity_ids(ids)
    }

    /// [`has_any_tags`](Self::has_any_tags), also matching the rows in `ids`: the rows a tag is
    /// worked out for when read (a host's network tier) without being stored on them.
    pub fn has_any_tags_or_ids(
        self,
        tag_ids: &[Uuid],
        entity_type: EntityDiscriminants,
        ids: &[Uuid],
    ) -> Self {
        if tag_ids.is_empty() {
            return self;
        }
        self.has_any_tags(tag_ids, entity_type).or_entity_ids(ids)
    }

    pub(super) fn push_any(&mut self, expr: &str, array: SqlValue) {
        self.conditions
            .push(format!("{} = ANY(${})", expr, self.values.len() + 1));
        self.values.push(array);
    }

    /// Entities whose virtualization parent is one of `service_ids`, and — when
    /// `include_null` is set — those with no parent at all.
    ///
    /// Both `hosts` and `services` carry `virtualization_service_id`, so this
    /// serves the Hosts tab's "Virtualized By" filter and the Services tab's
    /// "Containerized" filter alike. `include_null` is what makes the UI's
    /// "Not Virtualized" / "Not Containerized" choice expressible: those labels
    /// mean *no parent*, not a parent named that.
    pub fn virtualization_service_in(mut self, service_ids: &[Uuid], include_null: bool) -> Self {
        let col = self.qualify_column("virtualization_service_id");

        if service_ids.is_empty() {
            // Picking only "not virtualized" is a real choice; picking nothing
            // at all matches nothing.
            self.conditions.push(if include_null {
                format!("{} IS NULL", col)
            } else {
                "FALSE".to_string()
            });
            return self;
        }

        let in_clause = format!("{} = ANY(${})", col, self.values.len() + 1);

        self.conditions.push(if include_null {
            format!("({} OR {} IS NULL)", in_clause, col)
        } else {
            in_clause
        });
        self.values.push(SqlValue::UuidArray(service_ids.to_vec()));

        self
    }

    /// Hosts presented by interface `interface_id` (`hosts.virtualization_interface_id`).
    pub fn virtualization_interface_id(mut self, interface_id: &Uuid) -> Self {
        let col = self.qualify_column("virtualization_interface_id");
        self.conditions
            .push(format!("{} = ${}", col, self.values.len() + 1));
        self.values.push(SqlValue::Uuid(*interface_id));
        self
    }

    /// Entities whose virtualization parent is named one of `names`, and — when `include_null`
    /// is set — those with no parent at all.
    ///
    /// The name-keyed twin of [`Self::virtualization_service_in`]. "Virtualized By" and
    /// "Containerized" group and count on the parent's name (`COALESCE(parent.name, '')`), so a
    /// filter option is a name, and several runtimes can share one. The subquery reads the same
    /// row the ordering JOIN does, by id, without a validity condition, so a name the field-values
    /// count offers always matches the rows it counted. `IN (subquery)` keeps each entity one row.
    pub fn virtualization_service_named(mut self, names: &[String], include_null: bool) -> Self {
        let col = self.qualify_column("virtualization_service_id");

        if names.is_empty() {
            self.conditions.push(if include_null {
                format!("{} IS NULL", col)
            } else {
                "FALSE".to_string()
            });
            return self;
        }

        let in_clause = format!(
            "{} IN (SELECT parent.id FROM services parent WHERE parent.name = ANY(${}))",
            col,
            self.values.len() + 1
        );
        self.conditions.push(if include_null {
            format!("({} OR {} IS NULL)", in_clause, col)
        } else {
            in_clause
        });
        self.values.push(SqlValue::StringArray(names.to_vec()));

        self
    }

    /// The "Virtualized By" / "Containerized" filter as the list queries take it: parent ids,
    /// parent names and the "no parent" choice, each optional. With nothing selected the filter
    /// is unchanged. Ids and names given together must both hold.
    pub fn virtualization_parent(self, ids: &[Uuid], names: &[String], include_null: bool) -> Self {
        let filter = if names.is_empty() {
            self
        } else {
            self.virtualization_service_named(names, include_null)
        };
        if !ids.is_empty() || (include_null && names.is_empty()) {
            filter.virtualization_service_in(ids, include_null)
        } else {
            filter
        }
    }

    /// Hosts running a service named one of `names`.
    ///
    /// `IN (subquery)` rather than a JOIN so a host running several matching
    /// services is still one row: a JOIN would repeat it and inflate the
    /// paginated `COUNT(*)`.
    pub fn has_service_named(mut self, names: &[String]) -> Self {
        if names.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("id");

        self.conditions.push(format!(
            "{} IN (SELECT s.host_id FROM services s \
             WHERE s.valid_to IS NULL AND s.name = ANY(${}))",
            col,
            self.values.len() + 1
        ));
        self.values.push(SqlValue::StringArray(names.to_vec()));

        self
    }

    /// Services whose definition is one of `definitions` — the include-side
    /// counterpart to [`Self::service_definition_not_in`].
    pub fn service_definition_in(mut self, definitions: &[String]) -> Self {
        if definitions.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("service_definition");
        self.push_any(&col, SqlValue::StringArray(definitions.to_vec()));

        self
    }

    /// Entities belonging to one of `ids` daemons.
    pub fn daemon_ids(mut self, ids: &[Uuid]) -> Self {
        if ids.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("daemon_id");
        self.push_any(&col, SqlValue::UuidArray(ids.to_vec()));

        self
    }

    /// Discovery runs whose `discovery_type` discriminant is one of `types`.
    ///
    /// `discovery_type` is stored as JSONB, and the UI filters on its `type`
    /// tag, so the predicate reads that tag out rather than comparing whole
    /// documents.
    pub fn discovery_type_in(mut self, types: &[String]) -> Self {
        if types.is_empty() {
            self.conditions.push("FALSE".to_string());
            return self;
        }

        let col = self.qualify_column("discovery_type");
        self.push_any(
            &format!("{col}->>'type'"),
            SqlValue::StringArray(types.to_vec()),
        );

        self
    }

    pub fn to_where_clause(&self) -> String {
        if self.conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", self.conditions.join(" AND "))
        }
    }

    pub fn values(&self) -> &[SqlValue] {
        &self.values
    }
}

/// Neutralize LIKE wildcards in user input so they match literally.
/// Postgres' default LIKE escape character is a backslash, so no `ESCAPE`
/// clause is needed alongside this.
fn escape_like(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}
