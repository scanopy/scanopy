//! The key an install command reads from a file, so the AI agent that runs the command never sees
//! it. The file goes once the daemon or server connects, or after an hour.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, bail};
use uuid::Uuid;

use crate::installer::mcp::connection::Connection;
use crate::installer::server::download::replace_private;
use crate::server::daemons::r#impl::install_artifacts::quote_for_shell;
use crate::server::license::install_artifacts::quote_bash;

const LIFETIME: Duration = Duration::from_secs(60 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(15);

fn folder() -> anyhow::Result<PathBuf> {
    Ok(Connection::folder()?.join("setup"))
}

/// Saves `secret` in a new file only this user can read, and deletes the file once `connected` says
/// yes or its hour is over.
pub fn save_until<F, Fut>(secret: &str, connected: F) -> anyhow::Result<PathBuf>
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = bool> + Send,
{
    let file = save_in(&folder()?, secret)?;
    delete_when(file.clone(), connected);
    Ok(file)
}

fn save_in(folder: &Path, secret: &str) -> anyhow::Result<PathBuf> {
    let path = folder.join(Uuid::new_v4().to_string());
    write(&path, secret)?;
    Ok(path)
}

/// Writes a file that holds a key, readable only by this user, in a folder it creates if needed.
pub fn write(path: &Path, text: &str) -> anyhow::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .with_context(|| format!("Can't create {}", folder.display()))?;
    }
    replace_private(path, text.as_bytes(), None)
        .with_context(|| format!("Can't write {}", path.display()))
}

fn delete_when<F, Fut>(file: PathBuf, connected: F)
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = bool> + Send,
{
    tokio::spawn(async move {
        let wait = async {
            loop {
                tokio::time::sleep(CHECK_EVERY).await;
                if connected().await {
                    return;
                }
            }
        };
        let _ = tokio::time::timeout(LIFETIME, wait).await;
        let _ = std::fs::remove_file(&file);
    });
}

/// Deletes the files an earlier `scanopy mcp` left when its AI client closed: the ones past their
/// hour now, the others when it is over.
pub fn clean_up() {
    let Ok(files) = folder().and_then(|folder| Ok(std::fs::read_dir(folder)?)) else {
        return;
    };
    for file in files.flatten() {
        let age = file
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| SystemTime::now().duration_since(at).ok())
            .unwrap_or_default();
        tokio::spawn(async move {
            tokio::time::sleep(LIFETIME.saturating_sub(age)).await;
            let _ = std::fs::remove_file(file.path());
        });
    }
}

/// `command` with the key it takes as `flag placeholder` read from `file` instead: by path when it
/// runs on this machine, on standard input when it runs on `ssh_host`.
pub fn read_from_file(
    command: &str,
    flag: &str,
    placeholder: &str,
    file: &Path,
    ssh_host: Option<&str>,
) -> anyhow::Result<String> {
    let source = match ssh_host {
        Some(_) => "-".to_string(),
        None => quote_for_shell(&file.to_string_lossy()),
    };
    let key_file = format!("{flag}-file {source}");
    let command = [
        format!("{flag} '{placeholder}'"),
        format!("{flag} {placeholder}"),
    ]
    .iter()
    .fold(command.to_string(), |text, key| {
        text.replace(key, &key_file)
    });
    if command.contains(placeholder) || !command.contains(&key_file) {
        bail!("This version of scanopy can't read the server's install command. Upgrade scanopy");
    }
    Ok(match ssh_host {
        Some(host) => over_ssh(host, &command, file),
        None => command,
    })
}

/// Runs `command` on `host` with `file` on its standard input.
pub fn over_ssh(host: &str, command: &str, file: &Path) -> String {
    format!(
        "ssh {} {} < {}",
        quote_for_shell(host),
        quote_bash(command),
        quote_for_shell(&file.to_string_lossy())
    )
}

/// Refuses an SSH destination that `ssh` would read as an option.
pub fn check_ssh_host(host: &str) -> anyhow::Result<()> {
    if host.is_empty() || host.starts_with('-') || host.chars().any(char::is_whitespace) {
        bail!("ssh_host must be a host name, an address or user@host");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn only_the_owner_reads_a_saved_key() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let file = save_in(folder.path(), "scp_d_x").unwrap();
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }

    /// Runs the SSH form through a shell, with a stand-in `ssh` that runs what it is given.
    #[cfg(unix)]
    #[test]
    fn an_ssh_command_hands_the_key_over_on_standard_input() {
        let folder = tempfile::tempdir().unwrap();
        let file = save_in(folder.path(), "scp_d_x").unwrap();
        let command = read_from_file(
            "install() { echo \"$1\"; cat; }; install --key '<KEY>' 'it''s'",
            "--key",
            "<KEY>",
            &file,
            Some("root@10.0.0.5"),
        )
        .unwrap();
        assert!(!command.contains("scp_d_x"));
        let output = std::process::Command::new("bash")
            .arg("-c")
            .arg(format!("ssh() {{ bash -c \"$2\"; }}; {command}"))
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "--key-file\nscp_d_x"
        );
    }

    #[test]
    fn a_command_that_names_no_key_is_refused() {
        let file = Path::new("/keys/a");
        assert!(read_from_file("install", "--key", "<KEY>", file, None).is_err());
        assert!(read_from_file("K=<KEY> install", "--key", "<KEY>", file, None).is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_key_file_goes_when_the_daemon_connects_or_the_hour_ends() {
        let folder = tempfile::tempdir().unwrap();
        let connected = save_in(folder.path(), "a").unwrap();
        let silent = save_in(folder.path(), "b").unwrap();
        delete_when(connected.clone(), || async { true });
        delete_when(silent.clone(), || async { false });
        tokio::time::sleep(CHECK_EVERY * 2).await;
        assert!(!connected.exists());
        assert!(silent.exists());
        tokio::time::sleep(LIFETIME).await;
        assert!(!silent.exists());
    }
}
