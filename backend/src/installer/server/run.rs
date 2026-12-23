//! Running the setup's script, and waiting for the server it starts.

use super::*;

/// The method's script: the compose file and `docker compose up`, or the binary, PostgreSQL and
/// the service.
pub(super) struct RunInstall;

#[async_trait]
impl InstallStep<ServerInstall> for RunInstall {
    fn stage(&self) -> InstallStage {
        InstallStage::Service
    }
    fn describe(&self) -> &'static str {
        "Installing the server"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let script = ctx.settings.script().ok_or_else(|| {
            StepError::new(
                InstallFailure::UnsupportedPlatform,
                "the setup's operating system offers no install by this method",
            )
        })?;
        curl_for(&script)?;
        let mut command = script_command();
        if let Some(folder) = ctx.settings.offline_folder() {
            command.current_dir(folder);
        }
        ctx.settings.print_settings_change();
        let script_runner =
            move || -> std::io::Result<(std::process::ExitStatus, Option<String>)> {
                use std::io::{BufRead, BufReader};
                // The script runs unattended and its output goes through this pipe, so it gets no
                // terminal input: a question inside it (the integrated daemon's install asking which
                // daemon it replaces) would sit unseen behind the pipe, and Debian's `sudo use_pty`
                // would leave this terminal in raw mode while it waited.
                let mut child = command.stdout(Stdio::piped()).spawn()?;
                send_script(&mut child, &script)?;
                // The script announces each step as it starts. The last one announced is the one
                // that stopped it, which the failure names.
                let mut last_step = None;
                if let Some(stdout) = child.stdout.take() {
                    for line in BufReader::new(stdout).lines() {
                        let line = line?;
                        println!("{line}");
                        if let Some(step) = line.strip_prefix(STEP_PREFIX) {
                            last_step = Some(step.to_string());
                        }
                    }
                }
                Ok((child.wait()?, last_step))
            };
        let (status, last_step) = tokio::task::spawn_blocking(script_runner)
            .await
            .map_err(|e| StepError::new(InstallFailure::ServiceRegisterFailed, e))?
            .map_err(|e| StepError::new(InstallFailure::ServiceRegisterFailed, e))?;
        if status.success() {
            return Ok(());
        }
        let failure = script_failure(last_step.as_deref(), ctx.settings.args.docker);
        let details = match last_step {
            Some(step) => {
                format!("the install script stopped at \"{step}\" ({status}); its output is above")
            }
            None => format!("the install script stopped ({status}); its output is above"),
        };
        // An edited file that lost its password still reaches this point, since the install leaves
        // it alone.
        let details = if ctx.settings.existing.settings.is_some()
            && ctx.settings.uses_default_password()
        {
            format!(
                "{details}. {} has no {POSTGRES_PASSWORD_VAR}, so the server used the compose file's \
                 default password. If the database has another one, add \
                 {POSTGRES_PASSWORD_VAR}=<the database's password> to that file and run this again",
                ctx.settings.existing.file.display()
            )
        } else {
            details
        };
        Err(StepError::new(failure, details))
    }
}

/// This platform's shell, which runs the script [`send_script`] gives it. The script holds the key
/// and passwords. Other users can read a running command's arguments, and an interrupted install
/// would leave a file behind.
pub(super) fn script_command() -> Command {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("powershell");
        command.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            "& ([scriptblock]::Create((New-Object IO.StreamReader([Console]::OpenStandardInput(), \
             [Text.Encoding]::UTF8)).ReadToEnd()))",
        ]);
        command
    } else {
        Command::new("bash")
    };
    command.stdin(Stdio::piped());
    command
}

/// Checks that `script` finds the `curl` it downloads with. The script would stop halfway without it.
/// An npm install of this CLI doesn't need `curl`, so the host can lack it.
pub(super) fn curl_for(script: &str) -> Result<(), StepError> {
    let missing = cfg!(unix)
        && script.contains("curl ")
        && Command::new("curl")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err();
    if missing {
        return Err(StepError::new(
            InstallFailure::CurlMissing,
            "the install downloads with curl, and this machine doesn't have it",
        ));
    }
    Ok(())
}

/// Gives `child`, started from [`script_command`], its script. Bash reads all of a `{ }` group before
/// it runs any of it, and the group's commands get no input, so none of them can read the script.
pub(super) fn send_script(child: &mut std::process::Child, script: &str) -> std::io::Result<()> {
    let text = if cfg!(windows) {
        format!("{script}\n")
    } else {
        format!("{{\n{script}\n}} </dev/null\n")
    };
    match child.stdin.take() {
        Some(mut stdin) => std::io::Write::write_all(&mut stdin, text.as_bytes()),
        None => Ok(()),
    }
}

/// What a script that stopped at `last_step` failed at. A PostgreSQL step failed installing the
/// database, and a settings step writing a file. Otherwise the compose script's work after its downloads is starting the containers,
/// and the binary script's is placing and registering services.
pub(super) fn script_failure(last_step: Option<&str>, docker: bool) -> InstallFailure {
    if last_step.is_some_and(|step| step.contains("PostgreSQL")) {
        InstallFailure::DatabaseInstallFailed
    } else if last_step.is_some_and(|step| step.contains("settings")) {
        InstallFailure::WriteFailed
    } else if docker {
        InstallFailure::Crashed
    } else {
        InstallFailure::ServiceRegisterFailed
    }
}

/// The server that answers is this CLI's release or a later one. Docker starts an old image it
/// already has when a compose file names one, and the server then looks installed.
pub(super) struct RunsThisRelease;

#[async_trait]
impl<S: Send> InstallStep<S> for RunsThisRelease {
    fn stage(&self) -> InstallStage {
        InstallStage::Start
    }
    fn describe(&self) -> &'static str {
        "Checking the server's release"
    }
    async fn run(&self, _ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        let expected = env!("CARGO_PKG_VERSION");
        let Some(running) = upgrade::running_release().await else {
            return Err(StepError::warning(
                InstallFailure::Crashed,
                format!(
                    "the server didn't say which release it runs. This install is for {expected}"
                ),
            ));
        };
        if !runs_older(&running, expected) {
            return Ok(());
        }
        Err(StepError::warning(
            InstallFailure::Crashed,
            format!(
                "it still runs {running}, and this install is for {expected}. Check the image \
                 your compose file names, then run `scanopy server upgrade`"
            ),
        ))
    }
}

/// Whether the release at the end of `running` (`Scanopy Server 0.20.6`) is older than `expected`.
pub(super) fn runs_older(running: &str, expected: &str) -> bool {
    let version = |text: &str| semver::Version::parse(text.rsplit(' ').next()?).ok();
    version(running)
        .zip(version(expected))
        .is_some_and(|(running, expected)| running < expected)
}

/// The server answers its health check.
pub(super) struct WaitHealthy;

#[async_trait]
impl<S: Send> InstallStep<S> for WaitHealthy {
    fn stage(&self) -> InstallStage {
        InstallStage::Start
    }
    fn describe(&self) -> &'static str {
        "Waiting for the server to start"
    }
    async fn run(&self, _ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        let client = outbound::local_client()
            .timeout(HEALTH_POLL)
            .build()
            .map_err(|e| StepError::new(InstallFailure::Crashed, e))?;
        let url = format!("http://127.0.0.1:{SERVER_PORT}/api/health");
        let deadline = tokio::time::Instant::now() + HEALTH_WAIT;
        loop {
            if let Ok(response) = client.get(&url).send().await
                && response.status().is_success()
            {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(StepError::new(
                    InstallFailure::Crashed,
                    format!(
                        "the server didn't answer on port {SERVER_PORT} within {} minutes; its \
                         log says why",
                        HEALTH_WAIT.as_secs() / 60
                    ),
                ));
            }
            tokio::time::sleep(HEALTH_POLL).await;
        }
    }
}
