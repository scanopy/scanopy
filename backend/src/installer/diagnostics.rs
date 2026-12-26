//! What a failed install leaves on its host, gathered into one file for a bug report: the failure,
//! the service's log since this start, the service manager's record of it, and the host.
//!
//! The file stays on the host. The user reads it and attaches it themselves, so it never carries a
//! key or a password: every secret the install was given is replaced before it's written.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::installer::report::InstallTarget;
use crate::installer::runner::{Platform, StepError};

/// The most log lines a section keeps: the end of the log, where a crash says why.
const LOG_LINES: usize = 200;

/// Said in the file and in the terminal: the service manager keeps its record from other users.
const NOT_ELEVATED: &str = "This ran without administrator rights, so the service's log can be missing. Run it as root, or as an administrator on Windows, to include it.";

/// Stands in for every secret in the file.
const REDACTED: &str = "[redacted]";

/// The sections of one diagnostics file, in the order they're written.
pub struct Diagnostics {
    target: InstallTarget,
    elevated: bool,
    sections: Vec<(String, String)>,
}

impl Diagnostics {
    /// Starts with the host: OS, architecture, release and this CLI's version.
    pub fn new(target: InstallTarget) -> Self {
        Self::as_user(target, Platform::current().elevated)
    }

    fn as_user(target: InstallTarget, elevated: bool) -> Self {
        let mut host = format!(
            "OS: {} {}\nCLI version: {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            env!("CARGO_PKG_VERSION")
        );
        if let Ok(release) = std::fs::read_to_string("/etc/os-release")
            && let Some(name) = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="))
        {
            host.push_str(&format!("\nRelease: {}", name.trim_matches('"')));
        }
        if !elevated {
            host.push_str(&format!("\n{NOT_ELEVATED}"));
        }
        Self {
            target,
            elevated,
            sections: vec![("Host".to_string(), host)],
        }
    }

    /// The failure that stopped the install, with the detail the terminal printed.
    pub fn failure(&mut self, err: &StepError) {
        use crate::server::shared::types::metadata::TypeMetadataProvider;
        self.sections.push((
            "Failure".to_string(),
            format!(
                "{} ({})\nStage: {}\nDetail: {}",
                err.failure.name(),
                <&'static str>::from(err.failure),
                <&'static str>::from(err.failure.stage()),
                err.detail
            ),
        ));
    }

    /// The end of `log_file` from byte `start`, so a log kept from an earlier install adds nothing.
    pub fn log(&mut self, log_file: &Path, start: u64) {
        let body = log_since(log_file, start, LOG_LINES).unwrap_or_else(|| {
            format!(
                "Nothing written to {} since this start.",
                log_file.display()
            )
        });
        self.sections
            .push((format!("Log: {}", log_file.display()), body));
    }

    /// The service manager's record of the service: its state, and its recent events.
    pub fn service(&mut self, service_id: &str, launchd_label: &str) {
        for (title, program, args) in service_commands(service_id, launchd_label) {
            self.command(title, program, &args);
        }
    }

    /// The output of `program args`, or why it couldn't run.
    pub fn command(&mut self, title: &str, program: &str, args: &[String]) {
        let body = match Command::new(program).args(args).output() {
            Ok(out) => {
                let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
                text.push_str(&String::from_utf8_lossy(&out.stderr));
                text
            }
            Err(e) => format!("Couldn't run {program}: {e}"),
        };
        self.sections.push((title.to_string(), body));
    }

    /// The file's text, with each of `secrets` and every Scanopy key replaced.
    pub fn render(&self, secrets: &[&str]) -> String {
        let mut text = String::new();
        for (title, body) in &self.sections {
            text.push_str(&format!("===== {title} =====\n{}\n\n", body.trim_end()));
        }
        redact(&text, secrets)
    }

    /// Write the file into the directory the command ran in, or the temp directory when that one
    /// isn't writable, and return where it went.
    pub fn write(&self, secrets: &[&str]) -> std::io::Result<PathBuf> {
        let target: &'static str = self.target.into();
        let name = format!(
            "scanopy-{target}-diagnostics-{}.txt",
            crate::server::shared::clock::now().format("%Y%m%d-%H%M%S")
        );
        let text = self.render(secrets);
        let here = std::env::current_dir()?.join(&name);
        match std::fs::write(&here, &text) {
            Ok(()) => Ok(here),
            Err(_) => {
                let temp = std::env::temp_dir().join(&name);
                std::fs::write(&temp, &text)?;
                Ok(temp)
            }
        }
    }

    /// Write the file and print where, or why it couldn't be written. Never fails the command.
    pub fn save_and_print(&self, secrets: &[&str]) {
        match self.write(secrets) {
            Ok(path) => {
                println!(
                    "Saved what this host recorded to {}. Attach it to a bug report.",
                    path.display()
                );
                if !self.elevated {
                    println!("{NOT_ELEVATED}");
                }
            }
            Err(e) => println!("Couldn't save the diagnostics file: {e}"),
        }
    }
}

/// The last `max_lines` lines of `log_file` after byte `start`, or `None` when nothing was written
/// after it or the file can't be read.
pub(crate) fn log_since(log_file: &Path, start: u64, max_lines: usize) -> Option<String> {
    let log = std::fs::read(log_file).ok()?;
    let since = usize::try_from(start).map_or(&[][..], |start| log.get(start..).unwrap_or(&log));
    let since = String::from_utf8_lossy(since);
    if since.trim().is_empty() {
        return None;
    }
    let lines: Vec<&str> = since.lines().collect();
    Some(lines[lines.len().saturating_sub(max_lines)..].join("\n"))
}

/// Prefixes of the keys Scanopy issues: daemon and user API keys, and license keys (JWTs).
const KEY_PREFIXES: [&str; 2] = ["scp_", "eyJ"];

/// `text` with each of `secrets` replaced, and every word that starts like a Scanopy key, which a
/// log or config can carry even when the command didn't.
fn redact(text: &str, secrets: &[&str]) -> String {
    let mut text = text.to_string();
    for secret in secrets.iter().map(|s| s.trim()).filter(|s| s.len() >= 6) {
        text = text.replace(secret, REDACTED);
    }
    let is_key_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    let mut out = String::with_capacity(text.len());
    let mut word_start = true;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if word_start && KEY_PREFIXES.iter().any(|p| text[at..].starts_with(p)) {
            let end = text[at..]
                .find(|c: char| !is_key_char(c))
                .map_or(text.len(), |len| at + len);
            out.push_str(REDACTED);
            while chars.peek().is_some_and(|(i, _)| *i < end) {
                chars.next();
            }
            word_start = false;
            continue;
        }
        out.push(c);
        word_start = !is_key_char(c);
    }
    out
}

/// The commands that show a service's state and recent events on this OS.
fn service_commands(
    service_id: &str,
    launchd_label: &str,
) -> Vec<(&'static str, &'static str, Vec<String>)> {
    let owned = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    if cfg!(target_os = "linux") {
        vec![
            (
                "systemctl status",
                "systemctl",
                owned(&["status", service_id, "--no-pager", "--full"]),
            ),
            (
                "journalctl",
                "journalctl",
                owned(&["-u", service_id, "-n", "200", "--no-pager"]),
            ),
        ]
    } else if cfg!(target_os = "macos") {
        vec![(
            "launchctl print",
            "launchctl",
            vec!["print".to_string(), format!("system/{launchd_label}")],
        )]
    } else if cfg!(windows) {
        vec![
            ("sc queryex", "sc.exe", owned(&["queryex", service_id])),
            (
                "Service Control Manager events",
                "powershell",
                vec![
                    "-NoProfile".to_string(),
                    "-Command".to_string(),
                    format!(
                        "Get-WinEvent -FilterHashtable @{{LogName='System';ProviderName='Service Control Manager'}} -MaxEvents 200 | Where-Object {{ $_.Message -like '*{service_id}*' }} | Select-Object -First 30 | Format-List TimeCreated,Id,Message"
                    ),
                ],
            ),
        ]
    } else {
        vec![("service status", "service", owned(&[service_id, "status"]))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installer::report::InstallFailure;

    /// The file goes to a bug report, so nothing the install was given in secret reaches it: not
    /// the key or passwords from the command, and no Scanopy key the log or config carries.
    #[test]
    fn the_file_holds_no_secret_from_the_command_or_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("daemon.log");
        std::fs::write(
            &log,
            "registering with key scp_d_44BXO5pxX8FM2uqzIs02mk8U4eeUIPKQ\nconnect failed\n",
        )
        .unwrap();
        let mut diagnostics = Diagnostics::new(InstallTarget::Daemon);
        diagnostics.failure(&StepError::new(
            InstallFailure::Crashed,
            "exited; database password hunter2-secret rejected",
        ));
        diagnostics.log(&log, 0);
        diagnostics.command(
            "env",
            "echo",
            &["SCANOPY_LICENSE_KEY=eyJ0eXAi.eyJzdWIi.sig".to_string()],
        );
        let text = diagnostics.render(&["hunter2-secret", "eyJ0eXAiOiJKV1QiLicense"]);

        assert!(!text.contains("scp_d_44BXO5"), "{text}");
        assert!(!text.contains("hunter2-secret"), "{text}");
        assert!(
            !text.contains("eyJ0eXAi"),
            "a license key in the output is removed: {text}"
        );
        assert!(
            text.contains("connect failed"),
            "the log itself stays: {text}"
        );
        assert!(text.contains("crashed"), "the failure stays: {text}");
    }

    #[test]
    fn a_file_saved_without_administrator_rights_says_what_it_can_lack() {
        let file = |elevated| Diagnostics::as_user(InstallTarget::Server, elevated).render(&[]);
        assert!(file(false).contains(NOT_ELEVATED));
        assert!(!file(true).contains(NOT_ELEVATED));
    }

    /// A log kept from an earlier install says nothing about this start.
    #[test]
    fn the_log_section_holds_only_what_was_written_since_this_start() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("daemon.log");
        std::fs::write(&log, "earlier install\n").unwrap();
        let start = std::fs::metadata(&log).unwrap().len();
        assert_eq!(log_since(&log, start, LOG_LINES), None);
        std::fs::write(&log, "earlier install\nthis start\n").unwrap();
        assert_eq!(
            log_since(&log, start, LOG_LINES).as_deref(),
            Some("this start")
        );
    }
}
