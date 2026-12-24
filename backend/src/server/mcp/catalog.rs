//! The record types the tools read, with each one's endpoint and filters. All of it comes from
//! the OpenAPI spec, so a new filter or a renamed route reaches the tools with no change here.

use std::sync::LazyLock;

use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use strum::{EnumIter, IntoEnumIterator, IntoStaticStr};

use crate::server::openapi::full_spec;
use crate::server::shared::{
    entities::EntityDiscriminants,
    types::entity_field::{EntityField, Hop},
};

/// Parameters `scanopy_query` sets itself.
const RESERVED: &[&str] = &["limit", "offset", INCLUDE_CHILDREN];

const INCLUDE_CHILDREN: &str = "include_children";

pub struct Filter {
    pub name: String,
    pub description: String,
    /// The JSON type of one value.
    pub value_type: String,
    pub repeatable: bool,
    /// The values an enum filter takes.
    pub values: Vec<String>,
}

/// A file format records export as.
#[derive(
    Clone, Copy, PartialEq, Eq, EnumIter, IntoStaticStr, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ExportFormat {
    Csv,
    Zip,
}

/// A registry field the type's list endpoint carries, and where its JSON holds it.
pub struct RecordField {
    pub field: &'static EntityField,
    /// Dotted path from the record. A step into a list goes on into each of its items.
    pub json_path: String,
    /// The type of the child records at the path, which stand for themselves by name.
    pub children: Option<EntityDiscriminants>,
}

impl RecordField {
    /// Whether a list carries this field only when asked for child records. A host's addresses
    /// always come with it.
    pub fn needs_children(&self) -> bool {
        self.children
            .is_some_and(|child| child != EntityDiscriminants::IPAddress)
    }
}

pub struct RecordType {
    pub entity: EntityDiscriminants,
    pub list_path: String,
    pub fields: Vec<RecordField>,
    pub filters: Vec<Filter>,
    /// Whether the list can leave out child records.
    pub has_children: bool,
    /// The file formats its records export as.
    pub exports: Vec<ExportFormat>,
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

pub static RECORD_TYPES: LazyLock<Vec<RecordType>> = LazyLock::new(|| {
    let spec = serde_json::to_value(full_spec())
        .expect("the OpenAPI spec of this server's own routes is JSON");
    EntityDiscriminants::iter()
        .filter(|entity| is_readable(*entity))
        .filter_map(|entity| record_type(&spec, entity))
        .collect()
});

/// The type's list endpoint: the GET tagged with its plural name at the root of its routes.
fn list_endpoint(spec: &Value, entity: EntityDiscriminants) -> Option<(&String, &Value)> {
    let plural = entity.entity_name_plural();
    spec["paths"].as_object()?.iter().find_map(|(path, item)| {
        let is_root = path
            .strip_prefix("/api/v1/")
            .is_some_and(|rest| !rest.contains('/'));
        let operation = &item["get"];
        let tagged = operation["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().any(|tag| tag == plural));
        (is_root && tagged).then_some((path, operation))
    })
}

fn record_type(spec: &Value, entity: EntityDiscriminants) -> Option<RecordType> {
    let (path, operation) = list_endpoint(spec, entity)?;
    let parameters = operation["parameters"].as_array();
    let exports = |format: ExportFormat| {
        let format: &str = format.into();
        !spec["paths"][format!("{path}/export/{format}")]["get"].is_null()
    };
    let answer = &operation["responses"]["200"]["content"]["application/json"]["schema"];
    let record = property(spec, answer, "data")?;
    let has = |name: &str| parameters.is_some_and(|ps| ps.iter().any(|p| p["name"] == name));
    Some(RecordType {
        entity,
        list_path: path.clone(),
        has_children: has(INCLUDE_CHILDREN),
        fields: entity
            .fields()
            .iter()
            .filter(|field| !field.is_internal())
            .filter_map(|field| record_field(spec, field))
            .filter(|field| {
                let mut steps = field.json_path.split('.');
                steps
                    .try_fold(record, |schema, step| property(spec, schema, step))
                    .is_some()
            })
            .collect(),
        exports: ExportFormat::iter().filter(|f| exports(*f)).collect(),
        filters: parameters
            .into_iter()
            .flatten()
            .filter_map(|parameter| filter(spec, parameter))
            .collect(),
    })
}

/// Where a record's JSON would hold `field`. None for a field that only a second record holds. The
/// tools read a credential's settings through these, and the registry names them without secrets.
fn record_field(spec: &Value, field: &'static EntityField) -> Option<RecordField> {
    let (json_path, children) = match field.path {
        [] => (field.field?.to_string(), None),
        [Hop::Parent { key, .. }] => (key.to_string(), None),
        [Hop::Embedded { key: holder }, Hop::Parent { key, .. }] => {
            (format!("{holder}.{key}"), None)
        }
        [Hop::Children { entity, .. }] => {
            let (list_path, _) = list_endpoint(spec, *entity)?;
            let key = list_path.rsplit('/').next()?.replace('-', "_");
            (key, Some(*entity))
        }
        [Hop::Embedded { .. }]
        | [
            Hop::Embedded { .. },
            Hop::Embedded { .. } | Hop::Children { .. },
            ..,
        ]
        | [Hop::Embedded { .. }, Hop::Parent { .. }, _, ..]
        | [Hop::Parent { .. } | Hop::Children { .. }, _, ..] => return None,
    };
    Some(RecordField {
        field,
        json_path,
        children,
    })
}

/// The schema of `name` on what `schema` describes, or on each item when that is a list.
fn property<'a>(spec: &'a Value, schema: &'a Value, name: &str) -> Option<&'a Value> {
    if let Some(found) = schema["properties"].get(name) {
        return Some(found);
    }
    let reference = schema["$ref"].as_str().and_then(|r| r.strip_prefix('#'));
    let target = reference.and_then(|pointer| spec.pointer(pointer));
    let parts = ["allOf", "oneOf", "anyOf"].map(|key| schema[key].as_array());
    target
        .into_iter()
        .chain(schema.get("items"))
        .chain(parts.into_iter().flatten().flatten())
        .find_map(|part| property(spec, part, name))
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

/// How the tools read this record type, or an error listing the types they read.
pub fn of(entity: EntityDiscriminants) -> Result<&'static RecordType, String> {
    RECORD_TYPES
        .iter()
        .find(|t| t.entity == entity)
        .ok_or_else(|| {
            let names: Vec<&str> = RECORD_TYPES.iter().map(|t| t.entity.into()).collect();
            format!(
                "{} records can't be read here. Record types: {}",
                <&str>::from(entity),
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
            .is_some_and(|name| t.exports.iter().any(|f| <&str>::from(*f) == name))
    })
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
            "fields": self.fields.iter().map(|f| json!({
                "name": f.field.id,
                "label": f.field.label,
                "in_summary": f.field.summary && !f.needs_children(),
            })).collect::<Vec<_>>(),
        })
    }

    pub fn field_names(&self) -> Vec<String> {
        self.fields.iter().map(|f| f.field.id.to_string()).collect()
    }

    /// The parameter that makes a list carry the fields `names`, for a type whose list can leave out
    /// child records, or an error naming the fields this type has. Every record carries its id,
    /// asked for or not.
    pub fn children_param(&self, names: &[String]) -> Result<Option<(String, String)>, String> {
        let mut children = false;
        for name in names.iter().filter(|name| *name != "id") {
            let Some(field) = self.fields.iter().find(|f| f.field.id == name) else {
                return Err(format!(
                    "{} has no field '{name}'. Fields: {}",
                    <&str>::from(self.entity),
                    self.field_names().join(", ")
                ));
            };
            children |= field.needs_children();
        }
        Ok(self
            .has_children
            .then(|| (INCLUDE_CHILDREN.to_string(), children.to_string())))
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

    /// Every readable type resolves to a list endpoint whose answer has its fields, with a detail
    /// endpoint beside it.
    #[test]
    fn every_readable_type_has_its_routes() {
        let spec = serde_json::to_value(full_spec()).unwrap();
        for entity in EntityDiscriminants::iter().filter(|e| is_readable(*e)) {
            let record = of(entity).unwrap_or_else(|_| panic!("{entity} has no list endpoint"));
            assert!(!record.fields.is_empty(), "{entity} has no fields");
            let detail = format!("{}/{{id}}", record.list_path);
            assert!(
                !spec["paths"][&detail]["get"].is_null(),
                "{entity} has no {detail}"
            );
        }
    }
}
