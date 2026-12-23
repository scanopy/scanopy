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

/// What this host's PostgreSQL answers to `sql` in `database`, or None when it doesn't answer or
/// has no such database.
pub(super) fn ask_postgresql(database: &str, sql: &str) -> Option<String> {
    let out = Command::new("sudo")
        .args(["-u", "postgres", "psql", "-d", database, "-XAtc", sql])
        // The postgres user can't open a folder in /root.
        .current_dir("/")
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Whether PostgreSQL here has a scanopy database with tables in it. An install that stopped early
/// leaves an empty one.
pub(super) fn postgresql_has_scanopy_data() -> bool {
    ask_postgresql(
        "scanopy",
        "SELECT count(*) FROM pg_tables WHERE schemaname NOT IN ('pg_catalog', 'information_schema')",
    )
    .is_some_and(|tables| tables != "0")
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
        let uses_it = ctx
            .settings
            .new_settings()
            .is_some_and(|(_, new)| new.local_password.is_some());
        if cfg!(windows) || !uses_it {
            return Ok(());
        }
        let stop = |fix: String| {
            Err(StepError::new(
                InstallFailure::PostgresqlMissing,
                format!("{fix}, then run this again. Nothing was changed"),
            ))
        };
        let Some(version) = ask_postgresql("postgres", "SHOW server_version_num") else {
            // Without one, the install adds it.
            let Some(unit) = postgresql_unit() else {
                return Ok(());
            };
            let setup = match unit.strip_prefix("postgresql-") {
                Some(version) => format!("/usr/pgsql-{version}/bin/{unit}-setup initdb"),
                None => "postgresql-setup --initdb".to_string(),
            };
            return stop(format!(
                "PostgreSQL is installed and isn't running. Start it with `sudo systemctl enable --now \
                 {unit}` (on Rocky, RHEL and Fedora, run `sudo {setup}` first if it is new)"
            ));
        };
        let major = version.parse::<u32>().map_or(0, |number| number / 10_000);
        if major < POSTGRESQL_FLOOR {
            return stop(format!(
                "This server runs PostgreSQL {major}, and Scanopy needs {POSTGRESQL_FLOOR} or later. \
                 Upgrade it"
            ));
        }
        let pgcrypto = ask_postgresql(
            "postgres",
            "SELECT count(*) FROM pg_available_extensions WHERE name = 'pgcrypto'",
        );
        if pgcrypto.as_deref() != Some("1") {
            return stop(
                "PostgreSQL lacks the pgcrypto extension the server needs. Install its contrib package, \
                 postgresql-contrib or postgresql17-contrib for PostgreSQL 17 from postgresql.org"
                    .to_string(),
            );
        }
        Ok(())
    }
}
