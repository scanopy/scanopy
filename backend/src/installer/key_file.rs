//! Reading a key from a file, so the command that carries it holds no key. A command is kept by the
//! shell's history and, when an AI agent runs it, by the agent's chat.

use std::path::Path;

use anyhow::{Context, bail};

/// The key in `file`, or on standard input for `-`.
pub fn read_key(file: &Path) -> anyhow::Result<String> {
    let text = if file == Path::new("-") {
        std::io::read_to_string(std::io::stdin()).context("Can't read the key")?
    } else {
        std::fs::read_to_string(file).with_context(|| format!("Can't read {}", file.display()))?
    };
    match text.trim() {
        "" => bail!("{} holds no key", file.display()),
        key => Ok(key.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_file_is_read_without_its_line_end_and_an_empty_one_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("key");
        std::fs::write(&file, "scp_d_abc\n").unwrap();
        assert_eq!(read_key(&file).unwrap(), "scp_d_abc");
        std::fs::write(&file, "\n").unwrap();
        assert!(read_key(&file).is_err());
        assert!(read_key(&folder.path().join("missing")).is_err());
    }
}
