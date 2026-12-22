//! What a tool returns: records cut down to the fields asked for, inside a size limit.

use serde_json::{Map, Value, json};

use super::catalog;
use crate::server::shared::{
    entities::EntityDiscriminants,
    types::entity_field::{EntityField, Hop},
};

/// The largest answer a tool returns, about 8,000 tokens.
pub const MAX_ANSWER_BYTES: usize = 32 * 1024;

/// When a scan last reached the record. Every summary carries it, since "is this still there" is
/// behind most questions.
const LAST_SEEN: &str = "last_seen_at";

/// When someone dismissed the record. Only a dismissed one carries it, and lists leave those out.
const DISMISSED: &str = "dismissed_at";

/// `record` as its id, its registry `summary` fields and the `extra` fields.
pub fn summarize(
    entity: EntityDiscriminants,
    record: &Value,
    extra: &[String],
) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("id".to_string(), record["id"].clone());
    for field in catalog::fields(entity) {
        let asked = extra.iter().any(|name| name == field.id);
        if !field.summary && !asked && field.id != LAST_SEEN {
            continue;
        }
        if let Some(value) = read(field, record) {
            out.insert(field.id.to_string(), value);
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
pub fn full(entity: EntityDiscriminants, record: &Value) -> Value {
    match entity {
        // Its JSON holds the credential's settings. The registry fields name them without secrets.
        EntityDiscriminants::Credential => {
            let all: Vec<String> = catalog::fields(entity).map(|f| f.id.to_string()).collect();
            Value::Object(summarize(entity, record, &all))
        }
        _ => without_nulls(record.clone()),
    }
}

/// Refuses a field name the record type doesn't have. Every record carries its id, asked for or
/// not.
pub fn check_fields(entity: EntityDiscriminants, names: &[String]) -> Result<(), String> {
    let known: Vec<&str> = catalog::fields(entity).map(|f| f.id).collect();
    match names
        .iter()
        .find(|name| *name != "id" && !known.contains(&name.as_str()))
    {
        None => Ok(()),
        Some(name) => Err(format!(
            "{} has no field '{name}'. Fields: {}",
            <&str>::from(entity),
            known.join(", ")
        )),
    }
}

/// A field's value, when `record` carries it: a value of its own, the id of a related record, or
/// the names of the child records listed on it.
fn read(field: &EntityField, record: &Value) -> Option<Value> {
    let value = match field.path {
        [] => at(record, field.field?).clone(),
        [Hop::Parent { key, .. }] => record[*key].clone(),
        [Hop::Children { entity, .. }] => {
            let list_path = &catalog::of(*entity).ok()?.list_path;
            let key = list_path.rsplit('/').next()?.replace('-', "_");
            let children = record[key.as_str()].as_array()?;
            Value::Array(
                children
                    .iter()
                    .filter_map(|child| name(*entity, child).cloned())
                    .collect(),
            )
        }
        _ => return None,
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

/// The value at a dotted path.
fn at<'a>(value: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(value, |value, key| &value[key])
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

        let blob = Map::from_iter([("text".to_string(), json!("x".repeat(MAX_ANSWER_BYTES)))]);
        assert!(fit(blob).len() <= MAX_ANSWER_BYTES);
    }
}
