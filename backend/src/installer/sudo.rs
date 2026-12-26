//! Runs the `scanopy` command again through `sudo` when it needs root and doesn't have it.
//!
//! `sudo scanopy` can't find a copy npm installed under a user's own Node version, because sudo
//! searches its own fixed path. Re-running by absolute path works wherever the binary is.

use crate::installer::cli::{DaemonCommand, ServerCommand, Target};
use crate::installer::runner::Platform;

impl Target {
    /// Whether the command needs root: it changes the system, or reads a service's journal, which is
    /// empty for other users.
    fn needs_root(&self) -> bool {
        match self {
            Target::Daemon(command) => match command {
                DaemonCommand::Install(_)
                | DaemonCommand::Upgrade(_)
                | DaemonCommand::Uninstall(_)
                | DaemonCommand::Restart(_)
                | DaemonCommand::Diagnose(_) => true,
                DaemonCommand::Download(_) | DaemonCommand::List => false,
            },
            Target::Server(command) => match command {
                ServerCommand::Install(_)
                | ServerCommand::Uninstall(_)
                | ServerCommand::Upgrade(_)
                | ServerCommand::Diagnose => true,
                ServerCommand::Download(_) | ServerCommand::PackagePostgresql(_) => false,
            },
            // It writes only the user's own settings.
            Target::Mcp(_) => false,
        }
    }
}

/// Whether to ask for root through `sudo`: only for a command that needs it, and only with a
/// terminal to type the password in.
fn should_rerun(target: &Target, platform: &Platform) -> bool {
    target.needs_root() && !platform.elevated && platform.interactive
}

/// Whether `sudo` has to carry `name` over. It drops the environment, which holds the CLI's own
/// settings and the proxy its downloads go through.
fn is_carried(name: &str) -> bool {
    name.starts_with("SCANOPY_")
        || ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"]
            .iter()
            .any(|proxy| name.eq_ignore_ascii_case(proxy))
}

/// Replaces this process with the same command under `sudo` when it needs root. Returns when it
/// doesn't, or when there is no `sudo`: an install's own check then stops it with the fix, and
/// `diagnose` saves what this user can read.
#[allow(
    clippy::disallowed_methods,
    reason = "Hands the environment to sudo as it is"
)]
pub fn rerun_if_needed(target: &Target) {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    // sudo sets SUDO_UID. Still not root with it set means sudo ran this as another user, and
    // running it again wouldn't change that.
    if !should_rerun(target, &Platform::current()) || std::env::var_os("SUDO_UID").is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let sudo_works = Command::new("sudo")
        .arg("-V")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !sudo_works {
        return;
    }

    let mut sudo = Command::new("sudo");
    let carried: Vec<String> = std::env::vars_os()
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(|name| is_carried(name))
        .collect();
    if !carried.is_empty() {
        sudo.arg(format!("--preserve-env={}", carried.join(",")));
    }
    println!("This command needs root, so it runs through sudo. Enter your password if sudo asks.");
    let error = sudo
        .arg("--")
        .arg(exe)
        .args(std::env::args_os().skip(1))
        .exec();
    eprintln!("Couldn't run sudo: {error}");
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;
    use crate::installer::cli::Cli;

    fn target(args: &[&str]) -> Target {
        Cli::try_parse_from([&["scanopy"], args].concat())
            .unwrap()
            .target
    }

    #[test]
    fn only_an_unelevated_command_that_needs_root_reruns_and_only_with_a_terminal() {
        let platform = |elevated, interactive| Platform {
            elevated,
            interactive,
        };
        let restart = target(&["daemon", "restart"]);
        assert!(should_rerun(&restart, &platform(false, true)));
        assert!(!should_rerun(&restart, &platform(true, true)));
        assert!(!should_rerun(&restart, &platform(false, false)));

        // Its journal is empty without root.
        assert!(should_rerun(
            &target(&["server", "diagnose"]),
            &platform(false, true)
        ));

        let list = target(&["daemon", "list"]);
        assert!(!should_rerun(&list, &platform(false, true)));
    }

    #[test]
    fn sudo_carries_the_settings_and_proxy_and_nothing_else() {
        assert!(is_carried("SCANOPY_RELEASE_DIR"));
        assert!(is_carried("https_proxy"));
        assert!(!is_carried("PATH"));
        assert!(!is_carried("LD_PRELOAD"));
    }
}
