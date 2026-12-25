//! The PostgreSQL a Linux binary install keeps its data in.

use super::*;

/// The name of this host's PostgreSQL service. postgresql.org's packages put the version in it, such
/// as `postgresql-17`. A host with only the client has `psql` and no service.
pub(super) fn postgresql_unit() -> Option<String> {
    let out = Command::new("systemctl")
        .args(["list-unit-files", "--no-legend", "postgresql*.service"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next()?.strip_suffix(".service"))
        .find(|unit| !unit.contains('@'))
        .map(str::to_string)
}

/// What this host's PostgreSQL answers to `sql` in `database`, or why it doesn't.
fn ask_postgresql(database: &str, sql: &str) -> Result<String, String> {
    let out = Command::new("sudo")
        .args(["-u", "postgres", "psql", "-d", database, "-XAtc", sql])
        // The postgres user can't open a folder in /root.
        .current_dir("/")
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// [`ask_postgresql`] where PostgreSQL runs, so no answer stops the install.
fn ask_running_postgresql(database: &str, sql: &str) -> Result<String, StepError> {
    ask_postgresql(database, sql).map_err(|why| {
        not_ready(format!(
            "PostgreSQL runs here and refused a query: {why}\n    Fix that"
        ))
    })
}

fn not_ready(fix: String) -> StepError {
    StepError::new(
        InstallFailure::PostgresqlNotReady,
        format!("{fix}, then run this again. Nothing was changed"),
    )
}

/// Whether PostgreSQL runs on this host. False when none is installed. One that is installed and
/// doesn't answer stops the install, since it can hold an earlier server's data.
fn postgresql_runs() -> Result<bool, StepError> {
    let Err(why) = ask_postgresql("postgres", "SELECT 1") else {
        return Ok(true);
    };
    let Some(unit) = postgresql_unit() else {
        return Ok(false);
    };
    let setup = match unit.strip_prefix("postgresql-") {
        Some(version) => format!("/usr/pgsql-{version}/bin/{unit}-setup initdb"),
        None => "postgresql-setup --initdb".to_string(),
    };
    Err(not_ready(format!(
        "PostgreSQL is installed and doesn't answer: {why}\n    If it isn't running, start it with \
         `sudo systemctl enable --now {unit}` (on Rocky, RHEL and Fedora, run `sudo {setup}` first if \
         it is new)"
    )))
}

/// Whether PostgreSQL here has a scanopy database with tables in it. An install that stopped early
/// leaves an empty one.
pub(super) fn postgresql_has_scanopy_data() -> Result<bool, StepError> {
    let any =
        |database: &str, sql: &str| ask_running_postgresql(database, sql).map(|count| count != "0");
    Ok(postgresql_runs()?
        && any(
            "postgres",
            "SELECT count(*) FROM pg_database WHERE datname = 'scanopy'",
        )?
        && any(
            "scanopy",
            "SELECT count(*) FROM pg_tables WHERE schemaname NOT IN ('pg_catalog', 'information_schema')",
        )?)
}

/// The oldest PostgreSQL release the server runs on.
pub(super) const POSTGRESQL_FLOOR: u32 = 13;

/// The PostgreSQL already on this host runs, is new enough, and has the extension the server's
/// migrations create. Rocky, RHEL and Fedora start it only once it is initialized, and package its
/// extensions apart.
pub(super) struct PostgresqlReady;

#[async_trait]
impl InstallStep<ServerInstall> for PostgresqlReady {
    fn stage(&self) -> InstallStage {
        InstallStage::Settings
    }
    fn describe(&self) -> &'static str {
        "Checking PostgreSQL"
    }
    async fn run(&self, ctx: &mut InstallContext<ServerInstall>) -> Result<(), StepError> {
        let (_, new) = ctx.settings.new_settings()?;
        // Without PostgreSQL here, the install adds it.
        if cfg!(windows) || new.local_password().is_none() || !postgresql_runs()? {
            return Ok(());
        }
        let answer = ask_running_postgresql("postgres", "SHOW server_version_num")?;
        let Ok(version) = answer.parse::<u32>() else {
            return Err(not_ready(format!(
                "PostgreSQL gave \"{answer}\" as its version, which this install can't read. Check that \
                 it is {POSTGRESQL_FLOOR} or later"
            )));
        };
        let major = version / 10_000;
        if major < POSTGRESQL_FLOOR {
            return Err(not_ready(format!(
                "This server runs PostgreSQL {major}, and Scanopy needs {POSTGRESQL_FLOOR} or later. \
                 Upgrade it"
            )));
        }
        let pgcrypto = ask_running_postgresql(
            "postgres",
            "SELECT count(*) FROM pg_available_extensions WHERE name = 'pgcrypto'",
        )?;
        if pgcrypto != "1" {
            return Err(not_ready(
                "PostgreSQL lacks the pgcrypto extension the server needs. Install its contrib package, \
                 postgresql-contrib or postgresql17-contrib for PostgreSQL 17 from postgresql.org"
                    .to_string(),
            ));
        }
        Ok(())
    }
}
