//! A server's settings file (`.env` or `server.env`), changed one setting at a time, so a repeat
//! install keeps what the user added to it.

/// The file's lines in order. A quoted value that spans lines is one entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsFile {
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    /// None for a comment or a blank line.
    key: Option<String>,
    text: String,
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

/// `value` as Docker Compose, systemd and the Windows service all read it back: `$`, `#`, quotes
/// and backslashes mean something to at least one of them outside quotes.
fn quote(value: &str) -> String {
    if super::is_plain(value) {
        value.to_string()
    } else if value.contains('\'') {
        let escaped = value
            .replace('\\', r"\\")
            .replace('"', r#"\""#)
            .replace('$', r"\$");
        format!("\"{escaped}\"")
    } else {
        format!("'{value}'")
    }
}

impl SettingsFile {
    pub fn parse(text: &str) -> Self {
        let mut entries = Vec::new();
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            let mut entry = line.to_string();
            let key = setting(line).map(|(key, value)| {
                if value.starts_with(['"', '\'']) && quoted(value).is_none() {
                    let mut whole = value.to_string();
                    let mut rest = lines.clone();
                    while let Some(next) = rest.next() {
                        whole = format!("{whole}\n{next}");
                        if quoted(&whole).is_some() {
                            entry =
                                format!("{}{whole}", &line[..line.len() - line_value(line).len()]);
                            lines = rest;
                            break;
                        }
                    }
                }
                key.to_string()
            });
            entries.push(Entry { key, text: entry });
        }
        Self { entries }
    }

    /// The value the server gets for `key`. Of two lines for one key, Docker Compose and systemd
    /// use the last, and the Windows service the first.
    pub fn get(&self, key: &str) -> Option<String> {
        let entry = &self.entries[self.position(key)?];
        let value = line_value(&entry.text).trim();
        Some(quoted(value).unwrap_or_else(|| {
            let end = value.find(" #").unwrap_or(value.len());
            value[..end].trim_end().to_string()
        }))
    }

    fn position(&self, key: &str) -> Option<usize> {
        let is_key = |entry: &Entry| entry.key.as_deref() == Some(key);
        if cfg!(windows) {
            self.entries.iter().position(is_key)
        } else {
            self.entries.iter().rposition(is_key)
        }
    }

    /// Whether the file sets `key`, or names a file to read it from.
    pub fn sets(&self, key: &str) -> bool {
        self.get(key).is_some_and(|value| !value.is_empty()) || self.reads_from_file(key)
    }

    /// Whether the file names a file to read `key` from. The server refuses to start with both.
    pub fn reads_from_file(&self, key: &str) -> bool {
        self.position(&format!("{key}_FILE")).is_some()
    }

    /// Sets `key` where the file has it, or at the end.
    pub fn set(&mut self, key: &str, value: &str) {
        if self.get(key).as_deref() == Some(value) {
            return;
        }
        let entry = Entry {
            key: Some(key.to_string()),
            text: format!("{key}={}", quote(value)),
        };
        match self.position(key) {
            Some(at) => {
                self.entries[at] = entry.clone();
                self.entries
                    .retain(|e| e.key.as_deref() != Some(key) || *e == entry);
            }
            None => self.entries.push(entry),
        }
    }

    pub fn remove(&mut self, key: &str) {
        self.entries.retain(|e| e.key.as_deref() != Some(key));
    }

    /// The text after `prefix` on the comment line that starts with it.
    pub fn note(&self, prefix: &str) -> Option<&str> {
        self.entries
            .iter()
            .find_map(|e| e.text.strip_prefix(prefix))
    }

    /// Replaces the comment line that starts with `prefix`, or removes it when `text` is empty.
    pub fn set_note(&mut self, prefix: &str, text: &str) {
        self.entries.retain(|e| !e.text.starts_with(prefix));
        if !text.is_empty() {
            self.entries.push(Entry {
                key: None,
                text: format!("{prefix}{text}"),
            });
        }
    }

    /// The settings `self` has that `new` gives another value or leaves out.
    pub fn changed_in(&self, new: &Self) -> Vec<String> {
        let mut changed: Vec<String> = Vec::new();
        for key in self.entries.iter().filter_map(|e| e.key.as_ref()) {
            if self.get(key) != new.get(key) && !changed.contains(key) {
                changed.push(key.clone());
            }
        }
        changed
    }
}

/// Everything after a setting line's `=`.
fn line_value(line: &str) -> &str {
    line.split_once('=').map_or("", |(_, value)| value)
}

impl std::fmt::Display for SettingsFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.entries
            .iter()
            .try_for_each(|entry| writeln!(f, "{}", entry.text))
    }
}
