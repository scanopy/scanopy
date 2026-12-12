//! Build records, the Rust half of `ui/scripts/build-cache.js`, which describes the format: a
//! flat JSON object from an output's name to the fingerprint it was built from. The logo
//! catalog's `.logo-cache.json` is one (its fingerprint is the logo's URL). Every other record
//! maps a repo-relative path to `"<input sha256> <output sha256>"`.
//!
//! A cargo generator doesn't decide whether to run: `build-cache.js cargo` does that before cargo
//! builds, and passes `--cache-record <path> --cache-key <key>`. The generator then records its
//! outputs under that key after a complete run.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// An output's name to the fingerprint it was built from.
pub type Record = BTreeMap<String, String>;

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The record at `path`. A missing or unreadable file, or one holding anything but a flat object
/// of strings, reads as empty, so every entry misses.
pub fn read_record(path: &Path) -> Record {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Writes the record with sorted keys, only when it changed, through a temporary file so an
/// interrupted write leaves the old record or none.
pub fn write_record(path: &Path, record: &Record) -> io::Result<()> {
    let json = serde_json::to_string_pretty(record).map_err(io::Error::other)?;
    if fs::read(path).is_ok_and(|existing| existing == json.as_bytes()) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)
}

/// The fingerprint of an output built from `input_hash`.
pub fn entry_value(input_hash: &str, output: &[u8]) -> String {
    format!("{input_hash} {}", sha256_hex(output))
}

/// Whether the record says `output` was built from `input_hash` and the file is unchanged since.
/// `force` makes every entry miss.
pub fn is_fresh(record: &Record, name: &str, input_hash: &str, output: &Path, force: bool) -> bool {
    if force {
        return false;
    }
    let Some((recorded_input, recorded_output)) =
        record.get(name).and_then(|value| value.split_once(' '))
    else {
        return false;
    };
    recorded_input == input_hash
        && fs::read(output).is_ok_and(|bytes| sha256_hex(&bytes) == recorded_output)
}

/// The regular files directly in `dir`, sorted, leaving out dotfiles unless `dotfiles` is set.
pub fn files_in(dir: &Path, dotfiles: bool) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .filter(|entry| dotfiles || !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .collect();
    files.sort();
    files
}

/// `--cache-record <path> --cache-key <key>`, which `build-cache.js cargo` appends.
#[derive(Debug, PartialEq)]
pub struct CacheArgs {
    record: PathBuf,
    key: String,
}

impl CacheArgs {
    /// Both flags, or neither. One without the other is a caller bug, so it panics.
    pub fn from_args(args: &[String]) -> Option<Self> {
        let value = |flag: &str| {
            args.iter()
                .position(|a| a == flag)
                .map(|i| args.get(i + 1).cloned().expect("flag needs a value"))
        };
        match (value("--cache-record"), value("--cache-key")) {
            (Some(record), Some(key)) => Some(Self {
                record: record.into(),
                key,
            }),
            (None, None) => None,
            _ => panic!("--cache-record and --cache-key go together"),
        }
    }

    /// Records every output under the key, named by its path from the repo root.
    pub fn record_outputs(&self, outputs: &[PathBuf]) {
        let root = repo_root();
        let mut record = Record::new();
        for output in outputs {
            let bytes = fs::read(output)
                .unwrap_or_else(|e| panic!("Failed to read {}: {e}", output.display()));
            record.insert(record_name(&root, output), entry_value(&self.key, &bytes));
        }
        write_record(&self.record, &record)
            .unwrap_or_else(|e| panic!("Failed to write {}: {e}", self.record.display()));
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .expect("Failed to resolve the repo root")
}

/// `output` relative to `root`, `/`-separated, as `build-cache.js` names outputs.
fn record_name(root: &Path, output: &Path) -> String {
    let output = output
        .canonicalize()
        .unwrap_or_else(|e| panic!("Failed to resolve {}: {e}", output.display()));
    let relative = output
        .strip_prefix(root)
        .unwrap_or_else(|_| panic!("{} is outside the repo", output.display()));
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record_with(name: &str, value: &str) -> Record {
        Record::from([(name.to_string(), value.to_string())])
    }

    #[test]
    fn an_unchanged_output_from_the_same_input_is_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("out.json");
        fs::write(&output, b"built").unwrap();
        let record = record_with("out.json", &entry_value("in", b"built"));

        assert!(is_fresh(&record, "out.json", "in", &output, false));
    }

    #[test]
    fn a_changed_input_misses() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("out.json");
        fs::write(&output, b"built").unwrap();
        let record = record_with("out.json", &entry_value("in", b"built"));

        assert!(!is_fresh(&record, "out.json", "other", &output, false));
    }

    #[test]
    fn an_edited_or_deleted_output_misses() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("out.json");
        let record = record_with("out.json", &entry_value("in", b"built"));

        fs::write(&output, b"hand-edited").unwrap();
        assert!(!is_fresh(&record, "out.json", "in", &output, false));
        fs::remove_file(&output).unwrap();
        assert!(!is_fresh(&record, "out.json", "in", &output, false));
    }

    #[test]
    fn force_misses_a_fresh_entry() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("out.json");
        fs::write(&output, b"built").unwrap();
        let record = record_with("out.json", &entry_value("in", b"built"));

        assert!(!is_fresh(&record, "out.json", "in", &output, true));
    }

    #[test]
    fn a_corrupt_or_missing_record_reads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.json");

        assert!(read_record(&path).is_empty());
        for corrupt in ["{not json", "[\"a\"]", "{\"out.json\": 3}", ""] {
            fs::write(&path, corrupt).unwrap();
            assert!(
                read_record(&path).is_empty(),
                "{corrupt:?} read as a record"
            );
        }
    }

    #[test]
    fn a_written_record_reads_back_and_is_not_rewritten_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/record.json");
        let record = record_with("b", "2")
            .into_iter()
            .chain(record_with("a", "1"))
            .collect();

        write_record(&path, &record).unwrap();
        assert_eq!(read_record(&path), record);

        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_record(&path, &record).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    }

    #[test]
    fn recorded_outputs_are_fresh_under_their_key() {
        let root = repo_root();
        let dir = tempfile::tempdir_in(&root).unwrap();
        let output = dir.path().join("out.json");
        fs::write(&output, b"built").unwrap();
        let args = CacheArgs::from_args(&[
            "--cache-record".into(),
            dir.path().join("record.json").display().to_string(),
            "--cache-key".into(),
            "key".into(),
        ])
        .unwrap();

        args.record_outputs(std::slice::from_ref(&output));

        let record = read_record(&dir.path().join("record.json"));
        let name = record_name(&root, &output);
        assert!(name.ends_with("/out.json") && !name.starts_with('/') && !name.contains(".."));
        assert!(is_fresh(&record, &name, "key", &output, false));
    }
}
