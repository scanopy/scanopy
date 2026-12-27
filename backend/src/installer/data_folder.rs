//! The folder Scanopy keeps its settings, keys and logs in on Windows, `%ProgramData%\Scanopy`.
//! Only administrators and SYSTEM, which the services run as, have access to it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use async_trait::async_trait;

use crate::installer::report::{InstallFailure, InstallStage};
use crate::installer::runner::{InstallContext, InstallStep, StepError};

/// `%ProgramData%\Scanopy`. `None` on other systems.
#[allow(clippy::disallowed_methods, reason = "A variable of the host")]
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

/// [`limit_data_folder`] for `folder`, before an uninstall reads or removes what it holds. Leaves a
/// missing folder missing.
pub fn limit_for_uninstall(folder: &Path) -> anyhow::Result<()> {
    if std::fs::symlink_metadata(folder).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        return Ok(());
    }
    limit(folder)
}

fn limit(folder: &Path) -> anyhow::Result<()> {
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

/// Whether a service may write its log to `path` after [`limit_data_folder_at_start`] returned
/// `limited`. A log in the data folder needs the log and the folders around it limited. Other
/// problems in the folder leave the log usable, since it is where a service reports them.
pub fn may_log_to(path: &Path, limited: &anyhow::Result<()>) -> bool {
    let Ok(path) = std::path::absolute(path) else {
        return limited.is_ok();
    };
    limited.is_ok()
        || !in_data_folder(&path)
        || data_folder().is_some_and(|folder| is_log_limited(&path, &folder))
}

#[cfg(windows)]
fn is_log_limited(log: &Path, folder: &Path) -> bool {
    let limited = |path: &Path| windows_acl::is_limited(path).unwrap_or(false);
    let is_missing = std::fs::symlink_metadata(log).is_err_and(|e| e.kind() == ErrorKind::NotFound);
    let depth = log.components().count() - folder.components().count();
    (is_missing || limited(log)) && log.ancestors().skip(1).take(depth).all(limited)
}

#[cfg(not(windows))]
fn is_log_limited(_log: &Path, _folder: &Path) -> bool {
    true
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

/// Whether only administrators can change the program at `path` or its folder. On Windows, the account
/// running this counts as one. The folders above aren't checked: an account that can write to one of
/// them can still swap the program, as it can the daemon's.
pub fn only_administrators_change(path: &Path) -> bool {
    #[cfg(windows)]
    return windows_acl::only_administrators_change(path).unwrap_or(false);
    #[cfg(not(windows))]
    only_owner_changes(path, 0)
}

/// Whether the file at `path` and its folder belong to `owner`, and their modes let no other account
/// write to them. Access given through an ACL isn't seen. Not for a link, which can point anywhere.
#[cfg(unix)]
pub(crate) fn only_owner_changes(path: &Path, owner: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    let owned = |item: &Path, is_type: fn(&std::fs::Metadata) -> bool| {
        std::fs::symlink_metadata(item)
            .is_ok_and(|m| is_type(&m) && m.uid() == owner && m.mode() & 0o022 == 0)
    };
    owned(path, |m| m.is_file()) && path.parent().is_some_and(|dir| owned(dir, |m| m.is_dir()))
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
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Checks and changes each item through one open handle, which no maintained crate offers and icacls can't do"
)]
mod windows_security;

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

    #[cfg(windows)]
    #[test]
    fn only_the_data_folder_and_what_it_holds_count_as_in_it() {
        let folder = data_folder().unwrap();
        let upper = PathBuf::from(folder.to_string_lossy().to_uppercase());
        assert!(in_data_folder(&folder) && in_data_folder(&upper.join("daemon-bundle")));
        assert!(!in_data_folder(&folder.with_file_name("Scanopy2")));
        assert!(!in_data_folder(folder.parent().unwrap()));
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
