//! What a tool returns: records cut down to the fields asked for, inside a size limit.

use serde_json::{Map, Value, json};

use super::catalog::{RecordField, RecordType};
use crate::server::shared::entities::EntityDiscriminants;

/// The largest answer a tool returns, about 8,000 tokens.
pub const MAX_ANSWER_BYTES: usize = 32 * 1024;

/// When a scan last reached the record. Every summary carries it, since "is this still there" is
/// behind most questions.
const LAST_SEEN: &str = "last_seen_at";

/// When someone dismissed the record. Only a dismissed one carries it, and lists leave those out.
const DISMISSED: &str = "dismissed_at";

/// `record` as its id, its registry `summary` fields and the `extra` fields.
pub fn summarize(record_type: &RecordType, record: &Value, extra: &[String]) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("id".to_string(), record["id"].clone());
    for field in &record_type.fields {
        let id = field.field.id;
        if (field.field.summary || extra.iter().any(|name| name == id))
            && let Some(value) = read(field, record)
        {
            out.insert(id.to_string(), value);
        }
    }
    for key in [LAST_SEEN, DISMISSED] {
        if let at @ Value::String(_) = &record[key] {
            out.insert(key.to_string(), at.clone());
        }
    }
    out
}

/// Every field of `record` a caller can read.
pub fn full(record_type: &RecordType, record: &Value) -> Value {
    use EntityDiscriminants as E;
    match record_type.entity {
        // Its JSON holds the credential's settings. The registry fields name them without secrets.
        E::Credential
        // `catalog::is_readable` keeps these from the tools.
        | E::DaemonApiKey
        | E::UserApiKey
        | E::Invite
        | E::Share
        | E::Topology
        | E::Organization => {
            Value::Object(summarize(record_type, record, &record_type.field_names()))
        }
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
        | E::Tag
        | E::TagGroup
        | E::User
        | E::Server => without_nulls(record.clone()),
    }
}

/// A field's value, when `record` carries it: a value of its own, the id of a related record, or
/// the names of the child records listed on it.
fn read(field: &RecordField, record: &Value) -> Option<Value> {
    let found = at(record, &field.json_path);
    let value = match field.children {
        None => found,
        Some(entity) => found
            .as_array()?
            .iter()
            .filter_map(|child| name(entity, child).cloned())
            .collect(),
    };
    let empty = value.is_null() || value.as_array().is_some_and(Vec::is_empty);
    (!empty).then_some(value)
}

/// What the record is called: the first of its type's display fields it carries.
pub fn name(entity: EntityDiscriminants, record: &Value) -> Option<&Value> {
    entity
        .display_fields()
        .iter()
        .map(|field| &record[*field])
        .find(|value| !value.is_null())
}

/// The value at a dotted path. A list on the way gives the values of all its items.
fn at(value: &Value, path: &str) -> Value {
    path.split('.')
        .fold(value.clone(), |value, key| match value {
            Value::Array(items) => items
                .iter()
                .flat_map(|item| match &item[key] {
                    Value::Array(values) => values.clone(),
                    Value::Null => Vec::new(),
                    value => vec![value.clone()],
                })
                .collect(),
            value => value[key].clone(),
        })
}

fn without_nulls(value: Value) -> Value {
    match value {
        Value::Object(map) => map
            .into_iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k, without_nulls(v)))
            .collect(),
        Value::Array(items) => items.into_iter().map(without_nulls).collect(),
        value => value,
    }
}

/// `answer` as text within [`MAX_ANSWER_BYTES`]. Over it, the largest list is halved until the
/// answer fits, and `cut` says how much of each list is left. For a paged answer, which has an
/// `offset`, it also gives the offset to read on from. The next page would skip what was cut.
pub fn fit(mut answer: Map<String, Value>) -> String {
    let mut originals: Map<String, Value> = Map::new();
    loop {
        let text = json!(answer).to_string();
        if text.len() <= MAX_ANSWER_BYTES {
            return text;
        }
        let longest = answer
            .iter()
            .filter_map(|(key, value)| Some((key, value.as_array()?)))
            .filter(|(_, items)| !items.is_empty())
            .max_by_key(|(_, items)| json!(items).to_string().len())
            .map(|(key, items)| (key.clone(), items.len()));
        let Some((key, len)) = longest else {
            return json!({
                "error": "This record is too large to return. Ask for its parts with scanopy_query."
            })
            .to_string();
        };
        let kept = len / 2;
        if let Some(Value::Array(items)) = answer.get_mut(&key) {
            items.truncate(kept);
        }
        let original = originals.entry(key.clone()).or_insert(json!(len)).clone();
        let rest = match answer.get("offset").and_then(Value::as_u64) {
            // The next page would start with the same record.
            Some(offset) if kept == 0 => format!(
                "The first one is too large to return. Read on with offset {}.",
                offset + 1
            ),
            Some(offset) => format!("Read on with offset {}.", offset + kept as u64),
            None => "Ask about a smaller part for the rest.".to_string(),
        };
        let cut = answer.entry("cut").or_insert_with(|| json!({}));
        cut[key.as_str()] = json!(format!("Showing {kept} of {original}. {rest}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer over the limit is cut to fit and says how much is missing. A single value too
    /// large to cut still gives an answer under the limit.
    #[test]
    fn a_large_answer_is_cut_and_says_so() {
        let rows: Vec<Value> = (0..2_000)
            .map(|n| json!({ "name": format!("port {n}") }))
            .collect();
        let answer = Map::from_iter([
            ("offset".to_string(), json!(100)),
            ("ports".to_string(), json!(rows)),
        ]);
        let text = fit(answer);
        assert!(text.len() <= MAX_ANSWER_BYTES);
        let value: Value = serde_json::from_str(&text).unwrap();
        let left = value["ports"].as_array().unwrap().len();
        assert!(left > 0);
        let note = value["cut"]["ports"].as_str().unwrap();
        assert!(note.contains(&format!("{left} of 2000")), "{note}");
        assert!(note.ends_with(&format!("offset {}.", 100 + left)), "{note}");

        // One row over the limit is named and passed, so the next page starts after it.
        let row = json!({ "name": "x".repeat(MAX_ANSWER_BYTES) });
        let answer = Map::from_iter([
            ("offset".to_string(), json!(7)),
            ("issues".to_string(), json!([row, { "name": "small" }])),
        ]);
        let value: Value = serde_json::from_str(&fit(answer)).unwrap();
        let note = value["cut"]["issues"].as_str().unwrap();
        assert!(note.ends_with("offset 8."), "{note}");

        let blob = Map::from_iter([("text".to_string(), json!("x".repeat(MAX_ANSWER_BYTES)))]);
        assert!(fit(blob).len() <= MAX_ANSWER_BYTES);
    }
}
