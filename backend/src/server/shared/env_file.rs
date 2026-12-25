//! `SCANOPY_<NAME>_FILE` support: read a config value from a file whose path is in the env.
//!
//! Docker secrets, Kubernetes and Portainer mount secrets as files and pass their paths in
//! `<VAR>_FILE`. The server and the daemon load their config through [`EnvSettings`], which reads a
//! setting from its variable or its file. The process environment stays as it is, so a secret from a
//! file doesn't reach the programs they start.

use anyhow::{Result, anyhow};
use figment::{
    Figment, Metadata, Profile, Provider, Source,
    error::{Actual, Kind, OneOf},
    providers::Env,
    value::{Dict, Map, Value},
};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::HashSet;

/// Prefix of every setting: `SCANOPY_SERVER_PORT` sets the config field `server_port`.
pub const ENV_PREFIX: &str = "SCANOPY_";
const SUFFIX: &str = "_FILE";

/// The settings a program's environment gives it, in `SCANOPY_<NAME>` or in the file that
/// `SCANOPY_<NAME>_FILE` names.
pub struct EnvSettings {
    /// `SCANOPY_<NAME>` and the contents of its file.
    files: Vec<(String, String)>,
}

#[allow(
    clippy::disallowed_methods,
    reason = "The one place that reads settings from the environment"
)]
impl EnvSettings {
    /// Read the files. An unreadable one is an error, and so is a setting given both ways.
    ///
    /// `T` is the binary's config struct. A variable whose full name is itself a config field (the
    /// daemon's `SCANOPY_LOG_FILE` is `log_file`) is a plain value, not a file reference; that field
    /// takes a file through `SCANOPY_LOG_FILE_FILE`.
    pub fn read<T: Serialize + Default>() -> Result<Self> {
        let fields = config_field_names(&T::default())?;
        Ok(Self {
            files: resolve_file_vars(std::env::vars(), &fields)?,
        })
    }

    /// The value of `name`, a full variable name.
    pub fn var(&self, name: &str) -> Option<String> {
        self.files
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
            .or_else(|| std::env::var(name).ok())
    }

    /// Every variable of the environment, and every setting that comes from a file.
    pub fn vars(&self) -> impl Iterator<Item = (String, String)> {
        std::env::vars().chain(self.files.iter().cloned())
    }

    /// The settings as a config layer, for [`load_config`]. `field` gets a variable's name in lower
    /// case without the prefix and returns the config field it sets, or `None` to leave it out.
    pub fn layer(&self, field: fn(&str) -> Option<&str>) -> Figment {
        let env = Env::prefixed(ENV_PREFIX)
            .filter_map(move |key| Some(field(&key.as_str().to_lowercase())?.to_string().into()));
        let mut layer = Figment::from(Variables(env));
        for (key, value) in &self.files {
            let name = key.strip_prefix(ENV_PREFIX).map(str::to_lowercase);
            if let Some(field) = name.as_deref().and_then(field) {
                layer = layer.merge(FileSetting {
                    variable: format!("{key}{SUFFIX}"),
                    field: field.to_string(),
                    value: parse_setting(value),
                });
            }
        }
        layer
    }
}

/// `text` as Figment parses a variable, except that a number or a boolean stays text: a password of
/// digits is still a password. [`load_config`] converts it where the field isn't text.
fn parse_setting(text: &str) -> Value {
    match text.parse().expect("parsing a value can't fail") {
        Value::Num(..) | Value::Bool(..) => text.trim().into(),
        value => value,
    }
}

/// The settings from variables, with [`parse_setting`] in place of Figment's own parsing.
struct Variables(Env);

impl Provider for Variables {
    fn metadata(&self) -> Metadata {
        self.0.metadata()
    }

    fn data(&self) -> figment::Result<Map<Profile, Dict>> {
        let settings: Dict = self
            .0
            .iter()
            .map(|(field, text)| (field.to_string(), parse_setting(&text)))
            .collect();
        Ok(Profile::Default.collect(settings))
    }
}

/// A setting from a file. An error about it names the variable that holds the file's path.
struct FileSetting {
    variable: String,
    field: String,
    value: Value,
}

const FILE_SOURCE: &str = "the file named by";

impl Provider for FileSetting {
    fn metadata(&self) -> Metadata {
        Metadata::from(
            self.variable.clone(),
            Source::Custom(FILE_SOURCE.to_string()),
        )
        .interpolater(|_, keys| keys.join(".").to_uppercase())
    }

    fn data(&self) -> figment::Result<Map<Profile, Dict>> {
        let setting = Dict::from([(self.field.clone(), self.value.clone())]);
        Ok(Profile::Default.collect(setting))
    }
}

/// The config that `layers` give. An error leaves out a value that can be a secret: any from a file,
/// one that has the wrong type for a setting that isn't a number or a boolean, and the line of a
/// config file that doesn't parse.
pub fn load_config<T: DeserializeOwned>(layers: &Figment) -> Result<T> {
    layers.extract_lossy().map_err(config_error)
}

fn config_error(error: figment::Error) -> anyhow::Error {
    let causes: Vec<String> = error
        .into_iter()
        .map(|mut cause| {
            let source = cause.metadata.as_ref().and_then(|m| m.source.as_ref());
            let from_file = matches!(source, Some(Source::Custom(source)) if source == FILE_SOURCE);
            let can_be_secret =
                matches!(&cause.kind, Kind::InvalidType(_, expected) if !is_number_or_bool(expected));
            if from_file || can_be_secret {
                cause.kind = without_value(cause.kind);
            } else if let Kind::Message(message) = &mut cause.kind {
                // A syntax error says where it is, then quotes the line.
                let position = message.lines().next().unwrap_or_default().to_string();
                *message = position;
            }
            cause.to_string()
        })
        .collect();
    anyhow!("Configuration error: {}", causes.join("\n"))
}

/// Whether serde's name for the type a field `expected` is a number's or a boolean's.
fn is_number_or_bool(expected: &str) -> bool {
    let number = |prefix| {
        expected
            .strip_prefix(prefix)
            .is_some_and(|size| size == "size" || size.parse::<u8>().is_ok())
    };
    expected == "a boolean" || ['u', 'i', 'f'].into_iter().any(number)
}

/// `kind` with the type of the value it found instead of the value.
fn without_value(kind: Kind) -> Kind {
    let type_of = |found: Actual| match found {
        Actual::Str(text) if text.is_empty() => Actual::Str(text),
        Actual::Str(_) | Actual::Char(_) | Actual::Other(_) => Actual::Other("string".into()),
        Actual::Bool(_) => Actual::Other("bool".into()),
        Actual::Unsigned(_) | Actual::Signed(_) | Actual::Float(_) => {
            Actual::Other("number".into())
        }
        Actual::Bytes(_) => Actual::Other("bytes".into()),
        shape @ (Actual::Unit
        | Actual::Option
        | Actual::NewtypeStruct
        | Actual::Seq
        | Actual::Map
        | Actual::Enum
        | Actual::UnitVariant
        | Actual::NewtypeVariant
        | Actual::TupleVariant
        | Actual::StructVariant) => shape,
    };
    match kind {
        Kind::InvalidType(found, expected) => Kind::InvalidType(type_of(found), expected),
        Kind::InvalidValue(found, expected) => Kind::InvalidValue(type_of(found), expected),
        Kind::Unsupported(found) => Kind::Unsupported(type_of(found)),
        Kind::UnsupportedKey(found, expected) => Kind::UnsupportedKey(type_of(found), expected),
        Kind::UnknownVariant(_, expected) => {
            Kind::InvalidValue(Actual::Other("string".into()), OneOf(expected).to_string())
        }
        Kind::UnknownField(_, expected) => Kind::InvalidValue(
            Actual::Other("field name".into()),
            OneOf(expected).to_string(),
        ),
        Kind::Message(_) | Kind::ISizeOutOfRange(_) | Kind::USizeOutOfRange(_) => {
            Kind::Message("invalid value".into())
        }
        Kind::InvalidLength(..) | Kind::MissingField(_) | Kind::DuplicateField(_) => kind,
    }
}

fn config_field_names<T: Serialize>(config: &T) -> Result<HashSet<String>> {
    match serde_json::to_value(config)? {
        serde_json::Value::Object(map) => Ok(map.into_iter().map(|(k, _)| k).collect()),
        _ => Err(anyhow!("config does not serialize to an object")),
    }
}

/// Returns the `(SCANOPY_<NAME>, contents)` pairs. Errors name the variable and path, never
/// the file contents.
fn resolve_file_vars(
    vars: impl IntoIterator<Item = (String, String)>,
    fields: &HashSet<String>,
) -> Result<Vec<(String, String)>> {
    let vars: Vec<(String, String)> = vars.into_iter().collect();
    let is_set = |name: &str| vars.iter().any(|(k, _)| k == name);

    let mut resolved = Vec::new();
    for (key, path) in &vars {
        let Some(name) = key
            .strip_prefix(ENV_PREFIX)
            .and_then(|n| n.strip_suffix(SUFFIX))
            .filter(|n| !n.is_empty())
        else {
            continue;
        };
        if fields.contains(&format!("{name}{SUFFIX}").to_lowercase()) {
            continue;
        }

        let target = format!("{ENV_PREFIX}{name}");
        if is_set(&target) {
            return Err(anyhow!(
                "{target} and {key} are both set; set only one of them"
            ));
        }
        let contents = std::fs::read_to_string(path)
            .map_err(|e| anyhow!("{key}: cannot read file {path}: {e}"))?;
        resolved.push((target, contents.trim_end_matches(['\r', '\n']).to_string()));
    }
    Ok(resolved)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    /// Every setting of `T` that takes any text keeps it as it was written, from a variable and
    /// from a file. `expected` are settings that have to be among them.
    pub(crate) fn assert_text_settings_keep_their_text<T: Serialize + Default>(
        load: impl Fn() -> Result<T>,
        expected: &[&str],
    ) {
        let loaded = |field: &str, text: &str, from_file: bool| {
            let mut value = None;
            figment::Jail::expect_with(|jail| {
                let variable = format!("{ENV_PREFIX}{}", field.to_uppercase());
                if from_file {
                    jail.create_file("value", text)?;
                    jail.set_env(format!("{variable}{SUFFIX}"), "value");
                } else {
                    jail.set_env(variable, text);
                }
                value =
                    Some(load().map(|config| serde_json::to_value(config).unwrap()[field].clone()));
                Ok(())
            });
            value.expect("the jail ran")
        };
        let mut text_fields = config_field_names(&T::default()).unwrap();
        text_fields
            .retain(|field| loaded(field, "plain", false).is_ok_and(|value| value == "plain"));
        for field in expected {
            assert!(text_fields.contains(*field), "{field} takes any text");
        }
        for field in &text_fields {
            for text in ["12345678", "0012345678", "-5", "12.50", "true"] {
                for from_file in [false, true] {
                    let case = format!("{field}, from a file: {from_file}");
                    let value =
                        loaded(field, text, from_file).unwrap_or_else(|e| panic!("{case}: {e}"));
                    assert_eq!(value, text, "{case}");
                }
            }
        }
    }
    fn secret_file(contents: &str) -> NamedTempFile {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(contents.as_bytes()).unwrap();
        file
    }

    fn var(key: &str, value: &str) -> (String, String) {
        (key.to_string(), value.to_string())
    }

    fn path(file: &NamedTempFile) -> String {
        file.path().to_str().unwrap().to_string()
    }

    /// A setting means the same in a file as in its variable, whatever Figment makes of the text.
    #[test]
    #[serial_test::serial]
    fn a_file_value_parses_as_the_variable_does() {
        #[derive(Serialize, Default)]
        struct Config {}
        for text in [
            "plain", "42", "007", "\"42\"", "true", "[a, 2]", "{x=1}", "", " x ",
        ] {
            figment::Jail::expect_with(|jail| {
                jail.create_file("value", &format!("{text}\n"))?;
                jail.set_env("SCANOPY_DIRECT", text);
                jail.set_env("SCANOPY_SECRET_FILE", "value");
                let settings = EnvSettings::read::<Config>().unwrap();
                let layer = settings.layer(|name| Some(name));
                assert_eq!(
                    layer.extract_inner::<serde_json::Value>("secret")?,
                    layer.extract_inner::<serde_json::Value>("direct")?,
                    "{text:?}"
                );
                assert_eq!(
                    settings.var("SCANOPY_SECRET"),
                    settings.var("SCANOPY_DIRECT")
                );
                Ok(())
            });
        }
    }

    /// A number or a boolean is never a secret, so the error shows what is wrong with it.
    #[test]
    #[serial_test::serial]
    fn an_error_shows_the_value_a_number_or_boolean_was_given() {
        #[derive(Serialize, serde::Deserialize, Default, Debug)]
        struct Config {
            number: u16,
            switch: bool,
        }
        for (name, value) in [("NUMBER", "abc"), ("SWITCH", "maybe")] {
            figment::Jail::expect_with(|jail| {
                jail.set_env(format!("SCANOPY_{name}"), value);
                let layer = EnvSettings::read::<Config>()
                    .unwrap()
                    .layer(|name| Some(name));
                let layers =
                    Figment::from(figment::providers::Serialized::defaults(Config::default()))
                        .merge(layer);
                let error = load_config::<Config>(&layers).unwrap_err().to_string();
                assert!(error.contains(value), "{error}");
                Ok(())
            });
        }
    }

    #[test]
    #[serial_test::serial]
    fn an_error_about_a_file_names_its_variable_and_not_its_content() {
        #[derive(Serialize, serde::Deserialize, Default, Debug)]
        struct Config {
            number: u16,
            id: uuid::Uuid,
            log_type: LogType,
        }
        #[derive(Serialize, serde::Deserialize, Default, Debug)]
        enum LogType {
            #[default]
            Plain,
        }
        for (name, content) in [
            ("ID", "90210"),
            ("NUMBER", "hunter2"),
            ("NUMBER", "90210"),
            ("NUMBER", "-90210"),
            ("ID", "hunter2"),
            ("LOG_TYPE", "hunter2"),
        ] {
            figment::Jail::expect_with(|jail| {
                let variable = format!("SCANOPY_{name}_FILE");
                jail.create_file("value", content)?;
                jail.set_env(&variable, "value");
                let layer = EnvSettings::read::<Config>()
                    .unwrap()
                    .layer(|name| Some(name));
                let layers =
                    Figment::from(figment::providers::Serialized::defaults(Config::default()))
                        .merge(layer);
                let error = load_config::<Config>(&layers).unwrap_err().to_string();
                assert!(error.contains(&variable), "{error}");
                for part in [content, content.trim_start_matches('-')] {
                    assert!(!error.contains(part), "{error}");
                }
                Ok(())
            });
        }
    }

    #[test]
    fn value_read_from_file() {
        let file = secret_file("hunter2");
        let resolved = resolve_file_vars(
            [var("SCANOPY_SMTP_PASSWORD_FILE", &path(&file))],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(resolved, vec![var("SCANOPY_SMTP_PASSWORD", "hunter2")]);
    }

    #[test]
    fn trailing_newlines_trimmed_trailing_spaces_kept() {
        let lf = secret_file("secret\n");
        let crlf = secret_file("pass word \r\n");
        let resolved = resolve_file_vars(
            [
                var("SCANOPY_A_FILE", &path(&lf)),
                var("SCANOPY_B_FILE", &path(&crlf)),
            ],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(
            resolved,
            vec![var("SCANOPY_A", "secret"), var("SCANOPY_B", "pass word ")]
        );
    }

    #[test]
    fn both_plain_and_file_set_is_an_error_naming_the_variable() {
        let file = secret_file("from-file");
        let err = resolve_file_vars(
            [
                var("SCANOPY_DATABASE_URL", "postgres://plain"),
                var("SCANOPY_DATABASE_URL_FILE", &path(&file)),
            ],
            &HashSet::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("SCANOPY_DATABASE_URL_FILE"), "{err}");
        assert!(err.contains("SCANOPY_DATABASE_URL "), "{err}");
    }

    #[test]
    fn missing_file_is_an_error_naming_variable_and_path() {
        let err = resolve_file_vars(
            [var(
                "SCANOPY_METRICS_TOKEN_FILE",
                "/nonexistent/scanopy/token",
            )],
            &HashSet::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("SCANOPY_METRICS_TOKEN_FILE"), "{err}");
        assert!(err.contains("/nonexistent/scanopy/token"), "{err}");
    }

    #[test]
    fn non_utf8_file_error_omits_contents() {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(b"topsecret\xff").unwrap();
        let err = resolve_file_vars(
            [var("SCANOPY_STRIPE_SECRET_FILE", &path(&file))],
            &HashSet::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("SCANOPY_STRIPE_SECRET_FILE"), "{err}");
        assert!(!err.contains("topsecret"), "{err}");
    }

    #[test]
    fn field_whose_name_ends_in_file_is_a_plain_value() {
        #[derive(Serialize, Default)]
        struct Config {
            log_file: Option<String>,
        }
        let fields = config_field_names(&Config::default()).unwrap();
        let log = secret_file("/var/log/scanopy.log\n");

        let resolved = resolve_file_vars(
            [
                var("SCANOPY_LOG_FILE", "/var/log/daemon.log"),
                var("SCANOPY_LOG_FILE_FILE", &path(&log)),
            ],
            &fields,
        );
        // SCANOPY_LOG_FILE is the field itself; SCANOPY_LOG_FILE_FILE conflicts with it.
        assert!(
            resolved
                .unwrap_err()
                .to_string()
                .contains("SCANOPY_LOG_FILE_FILE")
        );

        let resolved =
            resolve_file_vars([var("SCANOPY_LOG_FILE", "/var/log/daemon.log")], &fields).unwrap();
        assert!(resolved.is_empty());

        let resolved =
            resolve_file_vars([var("SCANOPY_LOG_FILE_FILE", &path(&log))], &fields).unwrap();
        assert_eq!(
            resolved,
            vec![var("SCANOPY_LOG_FILE", "/var/log/scanopy.log")]
        );
    }

    #[test]
    fn other_prefixes_ignored() {
        let resolved = resolve_file_vars(
            [
                var("POSTGRES_PASSWORD_FILE", "/nonexistent"),
                var("SCANOPY__FILE", "/nonexistent"),
            ],
            &HashSet::new(),
        )
        .unwrap();
        assert!(resolved.is_empty());
    }
}
