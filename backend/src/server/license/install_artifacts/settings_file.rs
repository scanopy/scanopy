//! A server's settings file (`.env` or `server.env`): how an install writes it, and how it tells
//! its own file from one the user edited, which it never rewrites.

use std::path::Path;

use anyhow::Context;
use sha2::{Digest, Sha256};

use super::PREVIOUS_INSTANCE_IDS;

/// Starts the comment line with the hash of the file's other lines.
const HASH_NOTE: &str =
    "## Written by `scanopy server install`, which leaves this file alone once it's edited: ";

/// A server setting the installer looks up in a settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumIter, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub(crate) enum InstallerSetting {
    DatabaseUrl,
    InstanceId,
    IntegratedDaemonUrl,
    LicenseKey,
    PublicUrl,
    SmtpPassword,
}

impl InstallerSetting {
    /// The variable that gives the server this setting.
    pub(crate) fn env_var(self) -> String {
        crate::server::config::env_var(self.into())
    }
}

/// A settings file as the server reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsFile {
    text: String,
    settings: Vec<(String, String)>,
}

/// The setting a line sets, and its value as written.
fn setting(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let (key, value) = line
        .strip_prefix("export ")
        .unwrap_or(line)
        .split_once('=')?;
    let key = key.trim();
    let named = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    named.then_some((key, value.trim()))
}

/// The value inside its quotes, or None when `value` opens a quote it doesn't close.
fn quoted(value: &str) -> Option<String> {
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut inside = String::new();
    let mut chars = value[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            c if c == quote => return Some(inside),
            '\\' if quote == '"' => inside.push(match chars.next()? {
                'n' => '\n',
                escaped => escaped,
            }),
            c => inside.push(c),
        }
    }
    None
}

/// `value` as Docker Compose, systemd and the Windows service all read it back. `$`, `#`, quotes and
/// spaces mean something to at least one of them outside quotes, and Compose and the Windows
/// service read `\'` as a quote inside single ones.
fn quote(value: &str) -> String {
    if super::is_plain(value) && !value.contains(['#', '\\']) {
        value.to_string()
    } else if value.contains(['\'', '\\']) {
        let escaped = value
            .replace('\\', r"\\")
            .replace('"', r#"\""#)
            .replace('$', r"\$");
        format!("\"{escaped}\"")
    } else {
        format!("'{value}'")
    }
}

/// The hash of `text` without its hash line. Line endings don't count as an edit.
fn hash(text: &str) -> String {
    let mut hasher = Sha256::new();
    for line in text.lines().filter(|line| !line.starts_with(HASH_NOTE)) {
        hasher.update(line);
        hasher.update("\n");
    }
    hex::encode(hasher.finalize())
}

impl SettingsFile {
    /// The settings in `file`, or None when there is no such file.
    pub(crate) fn read(file: &Path) -> anyhow::Result<Option<Self>> {
        match std::fs::read(file) {
            Ok(text) => Ok(Some(Self::parse(&String::from_utf8_lossy(&text)))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("Failed to read {}", file.display())),
        }
    }

    pub fn parse(text: &str) -> Self {
        // Windows editors can save a byte-order mark, which would become part of the first key.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut settings = Vec::new();
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            let Some((key, value)) = setting(line) else {
                continue;
            };
            let value = if value.starts_with(['"', '\'']) {
                // A quoted value can span lines. One that never closes ends with its line.
                let mut whole = value.to_string();
                let mut rest = lines.clone();
                loop {
                    if let Some(inside) = quoted(&whole) {
                        lines = rest;
                        break inside;
                    }
                    match rest.next() {
                        Some(next) => whole = format!("{whole}\n{next}"),
                        None => break value.to_string(),
                    }
                }
            } else {
                let end = value.find(" #").unwrap_or(value.len());
                value[..end].trim_end().to_string()
            };
            settings.push((key.to_string(), value));
        }
        Self {
            text: text.to_string(),
            settings,
        }
    }

    /// The file an install writes: `settings`, `lines` as they are, and the hash that tells a later
    /// install nobody edited it.
    pub fn write(settings: &[(String, String)], lines: &[String]) -> Self {
        let text: String = settings
            .iter()
            .map(|(key, value)| format!("{key}={}\n", quote(value)))
            .chain(lines.iter().map(|line| format!("{line}\n")))
            .collect();
        Self::hashed(&text)
    }

    fn hashed(text: &str) -> Self {
        Self::parse(&format!("{HASH_NOTE}{}\n{text}", hash(text)))
    }

    /// The file with `settings` added at its end. A file nobody edited still counts as that.
    pub fn with(&self, settings: &[(String, String)]) -> Self {
        let added: String = settings
            .iter()
            .map(|(key, value)| format!("{key}={}\n", quote(value)))
            .collect();
        // The file's last line can lack its line break.
        let text = format!("{}\n{added}", self.text.trim_end());
        if !self.unedited() {
            return Self::parse(&text);
        }
        let own: String = text
            .lines()
            .filter(|line| !line.starts_with(HASH_NOTE))
            .map(|line| format!("{line}\n"))
            .collect();
        Self::hashed(&own)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the file is as an install wrote it. False once it's edited, and for a file v0.20.6 or
    /// earlier wrote, which has no hash.
    pub fn unedited(&self) -> bool {
        self.note(HASH_NOTE) == Some(&hash(&self.text))
    }

    /// Whether an install wrote the file, edited since or not. False for one v0.20.6 or v0.20.7
    /// wrote, which has no hash.
    pub fn written_by_install(&self) -> bool {
        self.note(HASH_NOTE).is_some()
    }

    /// The value the server gets for `key`. Of two lines for one key, Docker Compose and systemd
    /// use the last, and the Windows service the first.
    pub fn get(&self, key: &str) -> Option<&str> {
        let mut values = self.settings.iter().filter(|(k, _)| k == key);
        let found = if cfg!(windows) {
            values.next()
        } else {
            values.next_back()
        };
        found.map(|(_, value)| value.as_str())
    }

    /// The line that gives the server its value for `key`, as it is in the file.
    pub fn line(&self, key: &str) -> Option<&str> {
        let mut lines = self
            .text
            .lines()
            .filter(|line| setting(line).is_some_and(|(k, _)| k == key));
        if cfg!(windows) {
            lines.next()
        } else {
            lines.next_back()
        }
    }

    /// Every value the file has for `key`, the one the server gets first.
    pub fn all(&self, key: &str) -> Vec<&str> {
        let mut values: Vec<_> = self
            .settings
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, value)| value.as_str())
            .collect();
        if !cfg!(windows) {
            values.reverse();
        }
        values
    }

    /// The settings the file holds, each key once.
    pub fn keys(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = Vec::new();
        for (key, _) in &self.settings {
            if !keys.contains(&key.as_str()) {
                keys.push(key);
            }
        }
        keys
    }

    /// The text after `prefix` on the comment line that starts with it.
    pub fn note(&self, prefix: &str) -> Option<&str> {
        self.text.lines().find_map(|line| line.strip_prefix(prefix))
    }

    /// The ids the server was installed with, the latest first.
    pub fn instance_ids(&self) -> Vec<uuid::Uuid> {
        let current = self.all(&InstallerSetting::InstanceId.env_var());
        let previous = self.note(PREVIOUS_INSTANCE_IDS).unwrap_or_default();
        current
            .into_iter()
            .chain(previous.split_whitespace())
            .filter_map(|id| id.trim().parse().ok())
            .collect()
    }
}
