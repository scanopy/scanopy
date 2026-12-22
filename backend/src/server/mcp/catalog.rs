//! The record types the tools read, with each one's endpoint and filters. All of it comes from
//! the OpenAPI spec, so a new filter or a renamed route reaches the tools with no change here.

use std::sync::LazyLock;

use serde_json::{Value, json};
use strum::IntoEnumIterator;

use crate::server::shared::{
    entities::EntityDiscriminants, handlers::factory::collect_all_openapi_routes,
    types::entity_field::EntityField,
};

/// Parameters `scanopy_query` sets itself.
const RESERVED: &[&str] = &["limit", "offset", "include_children"];

pub struct Filter {
    pub name: String,
    pub description: String,
    /// The JSON type of one value.
    pub value_type: String,
    pub repeatable: bool,
    /// The values an enum filter takes.
    pub values: Vec<String>,
}

pub struct RecordType {
    pub entity: EntityDiscriminants,
    pub list_path: String,
    pub filters: Vec<Filter>,
    /// Whether the list can leave out child records.
    pub has_children: bool,
    /// The file formats its records export as.
    pub exports: Vec<&'static str>,
}

/// Whether the tools read this record type. Exhaustive, so a new type compiles only once someone
/// decides.
pub const fn is_readable(entity: EntityDiscriminants) -> bool {
    use EntityDiscriminants as E;
    match entity {
        E::Snapshot
        | E::Dependency
        | E::Site
        | E::Vlan
        | E::Subnet
        | E::Host
        | E::Service
        | E::IPAddress
        | E::Interface
        | E::Port
        | E::Binding
        | E::Discovery
        | E::Daemon
        | E::Credential
        | E::Tag
        | E::TagGroup
        | E::User
        | E::Server => true,
        // Keys, and links that let someone in.
        E::DaemonApiKey | E::UserApiKey | E::Invite | E::Share => false,
        // A whole diagram, far over any response limit.
        E::Topology => false,
        // One per key, with no list.
        E::Organization => false,
    }
}

/// The registry fields a caller can ask for. Internal fields stay out, and a credential's fields
/// name its settings, never its secrets.
pub fn fields(entity: EntityDiscriminants) -> impl Iterator<Item = &'static EntityField> {
    entity.fields().iter().filter(|f| !f.is_internal())
}

pub static RECORD_TYPES: LazyLock<Vec<RecordType>> = LazyLock::new(|| {
    let spec = serde_json::to_value(collect_all_openapi_routes()).unwrap_or_default();
    EntityDiscriminants::iter()
        .filter(|entity| is_readable(*entity))
        .filter_map(|entity| record_type(&spec, entity))
        .collect()
});

/// The type's list endpoint: the GET tagged with its plural name at the root of its routes.
fn record_type(spec: &Value, entity: EntityDiscriminants) -> Option<RecordType> {
    let plural = entity.entity_name_plural();
    let (path, operation) = spec["paths"].as_object()?.iter().find_map(|(path, item)| {
        let is_root = path
            .strip_prefix("/api/v1/")
            .is_some_and(|rest| !rest.contains('/'));
        let operation = &item["get"];
        let tagged = operation["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().any(|tag| tag == plural));
        (is_root && tagged).then_some((path, operation))
    })?;
    let parameters = operation["parameters"].as_array();
    let exports = |format: &str| !spec["paths"][format!("{path}/export/{format}")]["get"].is_null();
    let has = |name: &str| parameters.is_some_and(|ps| ps.iter().any(|p| p["name"] == name));
    Some(RecordType {
        entity,
        list_path: path.clone(),
        has_children: has("include_children"),
        exports: ["csv", "zip"].into_iter().filter(|f| exports(f)).collect(),
        filters: parameters
            .into_iter()
            .flatten()
            .filter_map(|parameter| filter(spec, parameter))
            .collect(),
    })
}

fn filter(spec: &Value, parameter: &Value) -> Option<Filter> {
    let name = parameter["name"].as_str()?;
    if RESERVED.contains(&name) {
        return None;
    }
    let schema = &parameter["schema"];
    let repeatable = !schema["items"].is_null();
    let value = resolve(spec, if repeatable { &schema["items"] } else { schema });
    Some(Filter {
        name: name.to_string(),
        description: parameter["description"]
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        value_type: match &value["type"] {
            Value::String(t) => t.clone(),
            Value::Array(types) => types
                .iter()
                .filter_map(Value::as_str)
                .find(|t| *t != "null")
                .unwrap_or("string")
                .to_string(),
            _ => "string".to_string(),
        },
        repeatable,
        values: value["enum"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
    })
}

/// Follows a `$ref`, or the `$ref` inside a nullable `oneOf`.
fn resolve<'a>(spec: &'a Value, schema: &'a Value) -> &'a Value {
    let reference = schema["$ref"].as_str().or_else(|| {
        schema["oneOf"]
            .as_array()?
            .iter()
            .find_map(|s| s["$ref"].as_str())
    });
    match reference.and_then(|r| r.strip_prefix('#')) {
        Some(pointer) => spec.pointer(pointer).unwrap_or(schema),
        None => schema,
    }
}

/// The record type named `name`, or an error listing the names.
pub fn find(name: &str) -> Result<&'static RecordType, String> {
    RECORD_TYPES
        .iter()
        .find(|t| <&str>::from(t.entity).eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| {
            let names: Vec<&str> = RECORD_TYPES.iter().map(|t| t.entity.into()).collect();
            format!(
                "Unknown record type '{name}'. Record types: {}",
                names.join(", ")
            )
        })
}

/// Whether `path` is the CSV or ZIP export of a type the tools read, which `scanopy mcp` saves on
/// the user's machine.
pub fn is_export(path: &str) -> bool {
    RECORD_TYPES.iter().any(|t| {
        path.strip_prefix(t.list_path.as_str())
            .and_then(|rest| rest.strip_prefix("/export/"))
            .is_some_and(|format| t.exports.contains(&format))
    })
}

pub fn of(entity: EntityDiscriminants) -> Result<&'static RecordType, String> {
    find(entity.into())
}

impl RecordType {
    pub fn describe(&self) -> Value {
        json!({
            "record_type": <&str>::from(self.entity),
            "exports_as": self.exports,
            "filters": self.filters.iter().map(|f| {
                let mut filter = json!({
                    "name": f.name,
                    "type": f.value_type,
                    "description": f.description,
                });
                if f.repeatable {
                    filter["takes_several"] = json!(true);
                }
                if !f.values.is_empty() {
                    filter["values"] = json!(f.values);
                }
                filter
            }).collect::<Vec<_>>(),
            "fields": fields(self.entity).map(|f| json!({
                "name": f.id,
                "label": f.label,
                "in_summary": f.summary,
            })).collect::<Vec<_>>(),
        })
    }

    /// `filters` as query parameters, or an error naming the filters this type takes.
    pub fn query(
        &self,
        filters: &serde_json::Map<String, Value>,
    ) -> Result<Vec<(String, String)>, String> {
        let mut query = Vec::new();
        for (name, value) in filters {
            if !self.filters.iter().any(|f| f.name == *name) {
                let names: Vec<&str> = self.filters.iter().map(|f| f.name.as_str()).collect();
                return Err(format!(
                    "{} has no filter '{name}'. Filters: {}",
                    <&str>::from(self.entity),
                    names.join(", ")
                ));
            }
            let values = match value {
                Value::Array(values) => values.as_slice(),
                value => std::slice::from_ref(value),
            };
            for value in values {
                let text = match value {
                    Value::String(text) => text.clone(),
                    Value::Bool(_) | Value::Number(_) => value.to_string(),
                    _ => {
                        return Err(format!(
                            "Filter '{name}' takes text, numbers, true or false, or a list of them"
                        ));
                    }
                };
                query.push((name.clone(), text));
            }
        }
        Ok(query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every readable type resolves to a list endpoint, with a detail endpoint beside it.
    #[test]
    fn every_readable_type_has_its_routes() {
        let spec = serde_json::to_value(collect_all_openapi_routes()).unwrap();
        for entity in EntityDiscriminants::iter().filter(|e| is_readable(*e)) {
            let record = of(entity).unwrap_or_else(|_| panic!("{entity} has no list endpoint"));
            let detail = format!("{}/{{id}}", record.list_path);
            assert!(
                !spec["paths"][&detail]["get"].is_null(),
                "{entity} has no {detail}"
            );
        }
    }
}
