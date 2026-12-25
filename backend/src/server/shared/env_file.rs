//! `SCANOPY_<NAME>_FILE` support: read a config value from a file whose path is in the env.
//!
//! Docker secrets, Kubernetes and Portainer mount secrets as files and pass their paths in
//! `<VAR>_FILE`. The server and the daemon load their config through [`EnvSettings`], which reads a
//! setting from its variable or its file. The process environment stays as it is, so a secret from a
//! file doesn't reach the programs they start.

use anyhow::{Result, anyhow};
use figment::{
    Figment, Metadata, Profile, Provider,
    providers::Env,
    value::{Dict, Map},
};
use serde::Serialize;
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

    /// The settings as a config layer, each value parsed as Figment parses a variable. `field` gets
    /// a variable's name in lower case without the prefix and returns the config field it sets, or
    /// `None` to leave it out.
    pub fn layer(&self, field: fn(&str) -> Option<&str>) -> Figment {
        let env = Env::prefixed(ENV_PREFIX)
            .filter_map(move |key| Some(field(&key.as_str().to_lowercase())?.to_string().into()));
        let files = self
            .files
            .iter()
            .filter_map(|(key, value)| {
                let name = key.strip_prefix(ENV_PREFIX)?.to_lowercase();
                let value = value.parse().expect("parsing a value can't fail");
                Some((field(&name)?.to_string(), value))
            })
            .collect();
        Figment::from(env).merge(FileLayer(files))
    }
}

/// The settings from files, under the name errors give the environment.
struct FileLayer(Dict);

impl Provider for FileLayer {
    fn metadata(&self) -> Metadata {
        #[allow(
            clippy::disallowed_methods,
            reason = "Takes the provider's name and reads no setting"
        )]
        Env::prefixed(ENV_PREFIX).metadata()
    }

    fn data(&self) -> figment::Result<Map<Profile, Dict>> {
        Ok(Profile::Default.collect(self.0.clone()))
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
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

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
