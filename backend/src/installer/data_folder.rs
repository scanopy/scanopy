//! The folder Scanopy keeps its settings, keys and logs in on Windows, `%ProgramData%\Scanopy`.
//! Only administrators and SYSTEM, which the services run as, have access to it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use async_trait::async_trait;

use crate::installer::report::{InstallFailure, InstallStage};
use crate::installer::runner::{InstallContext, InstallStep, StepError};

/// `%ProgramData%\Scanopy`. `None` on other systems.
pub fn data_folder() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    Some(PathBuf::from(std::env::var_os("ProgramData")?).join("Scanopy"))
}

/// Whether `path` is in the data folder. Windows paths ignore case.
pub fn in_data_folder(path: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    data_folder().is_some_and(|folder| lower(path).starts_with(lower(&folder)))
}

/// Limits the folder and all it holds to administrators and SYSTEM, making it when it isn't there.
/// Limits all it can, then fails with what it found: a link, or something that isn't an
/// administrator's. Does nothing on other systems.
pub fn limit_data_folder() -> anyhow::Result<()> {
    data_folder().map_or(Ok(()), |folder| limit(&folder))
}

/// [`limit_data_folder`] for `folder`.
pub fn limit(folder: &Path) -> anyhow::Result<()> {
    #[cfg(windows)]
    return windows_acl::limit(folder).or_else(|_| {
        // A file that is being deleted, or another Scanopy service doing the same.
        std::thread::sleep(Duration::from_secs(1));
        windows_acl::limit(folder)
    });
    #[cfg(not(windows))]
    {
        let _ = folder;
        Ok(())
    }
}

/// [`limit_data_folder`] with a time limit, so a service starts even when the check hangs.
pub fn limit_data_folder_at_start() -> anyhow::Result<()> {
    const LIMIT: Duration = Duration::from_secs(10);
    let (done, result) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(limit_data_folder()));
    match result.recv_timeout(LIMIT) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => {
            anyhow::bail!("The check took longer than {} seconds.", LIMIT.as_secs())
        }
        Err(RecvTimeoutError::Disconnected) => anyhow::bail!("The check stopped unexpectedly."),
    }
}

/// Runs [`limit_data_folder`] before an install or upgrade reads or writes a file in it.
pub struct LimitDataFolder;

#[async_trait]
impl<S: Send> InstallStep<S> for LimitDataFolder {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Limiting Scanopy's data folder to administrators"
    }
    async fn run(&self, _ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        limit_data_folder()
            .map_err(|e| StepError::new(InstallFailure::WriteFailed, format!("{e:#}")))
    }
}

/// `name` for a message. Characters that could break up or reorder a line become `?`.
#[cfg(any(windows, test))]
fn shown(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c == ' ' || c.is_ascii_graphic() || c.is_alphanumeric() {
                c
            } else {
                '?'
            }
        })
        .collect()
}

/// The PowerShell command that changes the permissions of the item itself. `None` for a path with a
/// character that isn't plain, since the person pastes the command.
#[cfg(any(windows, test))]
fn icacls(path: &str, change: &str) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || r" \:.-_~".contains(c);
    path.chars()
        .all(plain)
        .then(|| format!("icacls '{path}' {change} /L"))
}

#[cfg(windows)]
mod windows_acl;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_path_gets_a_command() {
        let folder = r"C:\ProgramData\Scanopy\daemon-bundle\";
        assert!(icacls(&format!("{folder}version 2_a~1.txt"), "/reset").is_some());
        for name in [
            "$(calc)",
            "a`b",
            "a'b",
            "a\u{2019}b",
            "a;b",
            "a\nb",
            "a\"b",
            "a&b",
        ] {
            assert_eq!(icacls(&format!("{folder}{name}"), "/reset"), None, "{name}");
        }
    }

    #[test]
    fn a_name_cannot_break_up_a_message() {
        for name in ["a\nERROR b", "a\r\u{1b}[2J", "a\u{2028}b", "a\u{202e}b"] {
            assert!(
                !shown(name).contains(|c: char| c.is_control() || "\u{2028}\u{202e}".contains(c))
            );
        }
    }
}
