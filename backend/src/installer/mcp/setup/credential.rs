//! `scanopy_create_credential`. Every secret is a file path on the daemon's host, so none passes
//! through the chat.

use std::collections::BTreeMap;

use anyhow::{anyhow, bail};
use rmcp::schemars::{self, JsonSchema, Schema, SchemaGenerator};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use strum::{IntoEnumIterator, VariantNames};
use uuid::Uuid;

use crate::installer::mcp::connection::Server;
use crate::server::credentials::r#impl::types::{
    CredentialTypeDiscriminants, DaemonPath, OsFamily, ScriptSource, SecretValue,
};
use crate::server::mcp::tool_routes::ToolRoute;
use crate::server::mcp::tools::{id_schema, ids_schema};
use crate::server::shared::types::field_definition::FieldType;

fn type_name(credential_type: CredentialTypeDiscriminants) -> &'static str {
    credential_type.into()
}

fn type_schema(_: &mut SchemaGenerator) -> Schema {
    let names: Vec<&str> = CredentialTypeDiscriminants::iter().map(type_name).collect();
    schemars::json_schema!({ "type": "string", "enum": names })
}

pub fn os_schema(_: &mut SchemaGenerator) -> Schema {
    schemars::json_schema!({ "type": "string", "enum": OsFamily::VARIANTS })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCredentialArgs {
    #[schemars(schema_with = "type_schema")]
    pub credential_type: CredentialTypeDiscriminants,
    /// The credential's name in Scanopy. Leave it out to list the type's fields.
    #[serde(default)]
    pub name: Option<String>,
    /// The type's fields that aren't secret, by id.
    #[serde(default)]
    pub fields: Map<String, Value>,
    /// For each secret field, by id, the path of the file on the daemon's host that holds it. The
    /// user creates the file. A certificate field takes a path here too.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    /// The operating system of the daemon that reads the files. Defaults to Unix, which covers
    /// Linux, macOS and FreeBSD.
    #[serde(default)]
    #[schemars(schema_with = "os_schema")]
    pub daemon_os: Option<OsFamily>,
    /// The SSH login credential this one runs over, for a type that needs one.
    #[serde(default)]
    #[schemars(schema_with = "id_schema")]
    pub login_credential_id: Option<Uuid>,
    /// Sites where every daemon tries this credential. Leave it out to pass the credential to
    /// scanopy_setup_daemon instead.
    #[serde(default)]
    #[schemars(schema_with = "ids_schema")]
    pub site_ids: Vec<Uuid>,
}

pub async fn create(server: &Server, args: CreateCredentialArgs) -> anyhow::Result<Value> {
    let credential_type = args.credential_type;
    let Some(name) = args.name.as_deref() else {
        return Ok(describe(credential_type));
    };
    let mut body = json!({
        "name": name,
        "credential_type": credential_body(credential_type, args.fields, &args.files)?,
        "login_credential_id": args.login_credential_id,
        "assigned_site_ids": args.site_ids,
    });
    if !args.files.is_empty() {
        body["daemon_os"] = json!(args.daemon_os.unwrap_or_default());
    }
    let created: Value = server
        .api(ToolRoute::CreateCredential, None, &[], Some(&body))
        .await?;
    Ok(json!({ "id": created["id"], "name": created["name"] }))
}

/// The type's fields, and where each value goes.
fn describe(credential_type: CredentialTypeDiscriminants) -> Value {
    let example = credential_type.to_credential_type();
    let fields: Vec<Value> = example
        .field_definitions()
        .iter()
        .map(|field| {
            let mut described = json!({
                "id": field.id,
                "label": field.label,
                "pass_in": if field.field_type.takes_file() { "files" } else { "fields" },
                "required": !field.optional,
            });
            let more = [
                ("options", json!(field.options)),
                ("default", json!(field.default_value)),
                ("help", json!(field.help_text)),
                (
                    "only_for",
                    json!(field.field_set.and_then(|set| set.required_values())),
                ),
            ];
            for (key, value) in more.into_iter().filter(|(_, value)| !value.is_null()) {
                described[key] = value;
            }
            described
        })
        .collect();
    json!({
        "credential_type": type_name(credential_type),
        "applies_to": example.targets(),
        "needs_login_credential": credential_type.requires_login(),
        "fields": fields,
    })
}

/// The credential's own settings as the API takes them, with a file path for every secret.
pub fn credential_body(
    credential_type: CredentialTypeDiscriminants,
    fields: Map<String, Value>,
    files: &BTreeMap<String, String>,
) -> anyhow::Result<Value> {
    let definitions = credential_type.to_credential_type().field_definitions();
    let type_name = type_name(credential_type);
    let definition = |id: &str| {
        definitions
            .iter()
            .find(|field| field.id == id)
            .ok_or_else(|| anyhow!("{type_name} has no field {id}"))
    };
    let mut body = Map::from_iter([("type".to_string(), json!(type_name))]);
    for (id, value) in fields {
        if definition(&id)?.field_type.takes_file() {
            bail!(
                "{id} is read from a file on the daemon's host. Pass that file's path in files, and never the value itself"
            );
        }
        body.insert(id, value);
    }
    for (id, path) in files {
        let path = DaemonPath::from(path.as_str());
        let source = match definition(id)?.field_type {
            FieldType::ScriptSource => json!(ScriptSource::DaemonFile { path }),
            ref field_type if field_type.takes_file() => json!(SecretValue::FilePath { path }),
            _ => bail!("{id} takes a value, not a file. Pass it in fields"),
        };
        body.insert(id.clone(), source);
    }
    Ok(Value::Object(body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::credentials::r#impl::types::CredentialType;

    fn map(value: Value) -> Map<String, Value> {
        serde_json::from_value(value).unwrap()
    }

    /// The agent picks a value of the dropdown, so it has to recognize it here.
    #[test]
    fn a_field_names_the_choices_it_is_for() {
        let described = describe(CredentialTypeDiscriminants::SnmpV3);
        let fields = described["fields"].as_array().unwrap();
        let options: Vec<&Value> = fields
            .iter()
            .filter_map(|field| field["options"].as_array())
            .flatten()
            .map(|option| &option["value"])
            .collect();
        let choices: Vec<&Value> = fields
            .iter()
            .filter_map(|field| field.get("only_for"))
            .flat_map(|choices| choices.as_array().unwrap())
            .collect();
        assert!(!choices.is_empty());
        assert!(choices.iter().all(|choice| options.contains(choice)));
    }

    #[test]
    fn a_secret_is_taken_only_as_a_file() {
        for credential_type in CredentialTypeDiscriminants::iter() {
            for field in credential_type.to_credential_type().field_definitions() {
                let given = map(json!({ field.id: "hunter2" }));
                let taken = credential_body(credential_type, given, &BTreeMap::new());
                assert_eq!(
                    taken.is_err(),
                    field.field_type.takes_file(),
                    "{}",
                    field.id
                );
                assert!(
                    !field.secret || field.field_type.takes_file(),
                    "{}",
                    field.id
                );
            }
        }
    }

    #[test]
    fn the_body_is_one_the_api_reads() {
        let body = credential_body(
            CredentialTypeDiscriminants::SnmpV3,
            map(json!({
                "security_name": "scanopy",
                "security_level": "AuthNoPriv",
                "auth_protocol": "Sha256",
            })),
            &BTreeMap::from([("auth_password".to_string(), "/etc/scanopy/auth".to_string())]),
        )
        .unwrap();
        let read: CredentialType = serde_json::from_value(body).unwrap();
        assert!(matches!(read, CredentialType::SnmpV3 { .. }));
    }
}
