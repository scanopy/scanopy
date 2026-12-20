//! Free-text search SQL, derived from the entity field registry.
//!
//! A field marked [`EntityField::searchable`] is searched where it is stored. Global search, list
//! search and topology search all read these fragments, so a field is findable everywhere it is
//! declared searchable, and nowhere else.
//!
//! - A column: `hosts.name::text ILIKE $1`.
//! - A path into a JSON column: `services.virtualization_metadata #>> '{details,image}' ILIKE $1`.
//! - One hop to related rows: the row matches when a related row matches on one of that entity's
//!   own searchable columns, one level deep. A host's `interfaces` field finds it by an interface
//!   MAC; a service's `host` field finds it by its host's name.

use std::collections::HashMap;
use std::sync::LazyLock;

use strum::IntoEnumIterator;

use crate::server::shared::entities::EntityDiscriminants;
use crate::server::shared::types::entity_field::{EntityField, Hop};

/// Which copies of related rows a search reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowScope {
    /// Current rows. A related table with SCD2 history is read at `valid_to IS NULL`, so a closed
    /// copy still keyed to a live row doesn't match for it.
    Live,
    /// One snapshot's closed copies. A copy's keys point at copies from the same snapshot
    /// (`SnapshotService::run_close_and_clone` remaps them), so the join alone keeps a related row
    /// inside the snapshot.
    Snapshot,
}

/// The alias a related row takes inside its `EXISTS`.
const RELATED: &str = "related";

/// The pattern parameter's placeholder in a fragment. [`StorableFilter::text_search`] replaces it
/// with the bound parameter.
///
/// [`StorableFilter::text_search`]: super::StorableFilter::text_search
pub const PATTERN: &str = "{}";

/// The SQL text of a searchable field stored on the row itself: a column, or a path into a JSON
/// column.
fn stored_value(alias: &str, field: &EntityField) -> Result<String, String> {
    if field.computed {
        return Err(format!("{} is computed, so no column holds it", field.id));
    }
    let Some(dotted) = field.field else {
        return Err(format!("{} names no value", field.id));
    };
    let mut parts = dotted.split('.');
    let column = parts.next().unwrap_or(dotted);
    let path: Vec<&str> = parts.collect();
    Ok(if path.is_empty() {
        format!("{alias}.{column}::text")
    } else {
        format!("{alias}.{column} #>> '{{{}}}'", path.join(","))
    })
}

/// The conditions matching `entity`'s own searchable columns, read on `alias`.
fn stored_matches(entity: EntityDiscriminants, alias: &str) -> Result<Vec<String>, String> {
    entity
        .fields()
        .iter()
        .filter(|f| f.is_searchable() && !f.computed && f.path.is_empty())
        .map(|f| Ok(format!("{} ILIKE {PATTERN}", stored_value(alias, f)?)))
        .collect()
}

/// The condition matching a row through the rows one hop away.
fn related_match(table: &str, field: &EntityField, scope: RowScope) -> Result<String, String> {
    let [hop] = field.path else {
        return Err(format!(
            "{} reaches its value through {} hops; search follows one",
            field.id,
            field.path.len()
        ));
    };
    let (target, join) = match *hop {
        // `to_jsonb` reads a uuid, a uuid array and a JSON array of ids alike.
        Hop::Parent { entity, key, .. } if field.many => (
            entity,
            format!("to_jsonb({table}.{key}) @> to_jsonb({RELATED}.id)"),
        ),
        Hop::Parent { entity, key, .. } => (entity, format!("{RELATED}.id = {table}.{key}")),
        Hop::Children { entity, key } => (entity, format!("{RELATED}.{key} = {table}.id")),
        Hop::Embedded { key } => {
            return Err(format!(
                "{} reads the embedded {key}, which has no table to search",
                field.id
            ));
        }
    };
    let matches = stored_matches(target, RELATED)?;
    if matches.is_empty() {
        return Err(format!(
            "{} reaches {target}, which has no searchable column",
            field.id
        ));
    }
    let stored = target.table();
    let live = match scope {
        RowScope::Live if stored.has_scd2 => format!(" AND {RELATED}.valid_to IS NULL"),
        _ => String::new(),
    };
    Ok(format!(
        "EXISTS (SELECT 1 FROM {} {RELATED} WHERE {join}{live} AND ({}))",
        stored.name,
        matches.join(" OR ")
    ))
}

/// Every condition a free-text search of `entity` ORs together, one per searchable field, each
/// holding [`PATTERN`] where the pattern goes. Empty for an entity with no searchable field.
pub fn derive_fragments(
    entity: EntityDiscriminants,
    scope: RowScope,
) -> Result<Vec<String>, String> {
    let table = entity.table().name;
    entity
        .fields()
        .iter()
        .filter(|f| f.is_searchable() && f.has_sql())
        .map(|f| {
            if f.path.is_empty() {
                Ok(format!("{} ILIKE {PATTERN}", stored_value(table, f)?))
            } else {
                related_match(table, f, scope)
            }
        })
        .collect()
}

type Fragments = HashMap<(EntityDiscriminants, RowScope), Vec<String>>;

static FRAGMENTS: LazyLock<Fragments> = LazyLock::new(|| {
    let mut fragments = Fragments::new();
    for entity in EntityDiscriminants::iter() {
        for scope in [RowScope::Live, RowScope::Snapshot] {
            // `every_searchable_field_derives_its_sql` holds every registry entry to this.
            let derived = derive_fragments(entity, scope)
                .unwrap_or_else(|e| panic!("{entity}'s search fields: {e}"));
            fragments.insert((entity, scope), derived);
        }
    }
    fragments
});

/// `entity`'s search conditions, derived once.
pub fn fragments(entity: EntityDiscriminants, scope: RowScope) -> &'static [String] {
    FRAGMENTS
        .get(&(entity, scope))
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// Whether a free-text search can match `entity` at all.
pub fn is_searchable(entity: EntityDiscriminants) -> bool {
    !fragments(entity, RowScope::Live).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::types::entity_field::Search;

    /// `unsearchable` on a field search wouldn't read anyway is a declaration nobody reads.
    #[test]
    fn every_unsearchable_field_would_otherwise_be_searched() {
        for entity in EntityDiscriminants::iter() {
            for f in entity.fields() {
                let by_format = f.searched_by_format();
                match f.search {
                    Search::Never(reason) => {
                        assert!(by_format, "{entity}.{} isn't searched by its format", f.id);
                        assert!(
                            !reason.trim().is_empty(),
                            "{entity}.{} needs a reason",
                            f.id
                        );
                    }
                    Search::ByFormat => {}
                }
            }
        }
    }

    /// Every searchable field is stored where search can read it: a column, a JSON path, or one
    /// hop to an entity with searchable columns.
    #[test]
    fn every_searchable_field_derives_its_sql() {
        for entity in EntityDiscriminants::iter() {
            for scope in [RowScope::Live, RowScope::Snapshot] {
                if let Err(e) = derive_fragments(entity, scope) {
                    panic!("{entity}: {e}");
                }
            }
        }
    }
}
