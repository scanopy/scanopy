//! The Linux install commands: bash, run under `in_bash`, with systemd and apt for the binary.

use super::*;

/// Ends the name of a settings file being written, before it takes the real one's place.
pub(crate) const NEW_SUFFIX: &str = ".scanopy-new";

/// Writes `settings` to `file`, saving a copy of the file it replaces, or nothing when the host's file
/// stays. The text travels as base64, since a value can hold anything a shell would expand. It goes
/// to a private file that then takes `file`'s place, so an interrupted write leaves the old one
/// whole. Every file here holds the license key and passwords, so only its owner can read it, unless
/// the user gave the old one other permissions. `sudo` runs each command that touches them, or is
/// empty.
fn write_settings(settings: &NewSettings, file: &str, owner: &str, sudo: &str) -> String {
    use base64ct::Encoding;
    let Some(new) = &settings.file else {
        return String::new();
    };
    let backup = settings.backup_suffix.as_ref().map_or_else(String::new, |suffix| {
        format!("# Save a copy of the earlier settings as {file}.{suffix}\n{sudo}install -m 600 {file} {file}.{suffix}\n")
    });
    format!(
        r#"{backup}# Write your settings and license key to {file}
## Where a link points, so the link stays
SETTINGS="$({sudo}readlink -f {file})"
NEW_SETTINGS="$({sudo}mktemp "$SETTINGS{NEW_SUFFIX}.XXXXXX")"
echo '{}' | base64 -d | {sudo}tee "$NEW_SETTINGS" >/dev/null
{owner}if {sudo}test -f "$SETTINGS"; then {sudo}chmod --reference="$SETTINGS" "$NEW_SETTINGS"; fi
{sudo}mv -f "$NEW_SETTINGS" "$SETTINGS"
"#,
        base64ct::Base64::encode_string(new.text().as_bytes())
    )
}

/// Writes `.env`, runs `place`, and starts the stack.
fn compose_start(settings: &NewSettings, place: &str, compose: &str, up_flags: &str) -> String {
    // The CLI runs as root, and the folder can belong to the user who runs Compose in it.
    let owner = "[ ! -f \"$SETTINGS\" ] || chown --reference=\"$SETTINGS\" \"$NEW_SETTINGS\"\n";
    format!(
        r#"{}{place}# Start Scanopy
{compose} up -d{up_flags}
# Wait up to 3 minutes for the server to start, then check it runs as "commercial"
{WAIT_FOR_SERVER}
{VERIFY_COMMAND}"#,
        write_settings(settings, ".env", owner, "")
    )
}

/// `docker compose` for a new install, run in its folder.
fn new_compose() -> String {
    format!("docker compose -f {COMPOSE_FILE}")
}

/// Installs into a new `scanopy` folder, or repairs `stack` where it is, with its own compose
/// files. A compose file that is gone is downloaded again.
pub(super) fn compose_install(
    settings: &NewSettings,
    source: DownloadSource,
    stack: Option<&ComposeStack>,
) -> String {
    let url = source.server_compose_url();
    let Some(stack) = stack else {
        // The compose file takes its name once `.env` is there. One without the other then means a
        // server someone else set up, which the install stops for.
        return format!(
            "# Download the compose file into a scanopy folder\nmkdir -p scanopy && cd scanopy\ncurl -fsSL -o {COMPOSE_FILE}.new {url}\n{}",
            compose_start(
                settings,
                &format!("mv {COMPOSE_FILE}.new {COMPOSE_FILE}\n"),
                &new_compose(),
                ""
            )
        );
    };
    let restore = stack.server_file().map_or_else(String::new, |file| {
        format!("[ -f {file} ] || curl -fsSL -o {file} {url}\n")
    });
    format!(
        "# Use the compose files in the installed server's folder\ncd {}\n{restore}{}",
        quote_bash(&stack.folder),
        compose_start(settings, "", &stack.command(), "")
    )
}

/// Downloads the compose file into a `scanopy` folder. `scanopy server download` then fetches the
/// images and the CLI for every architecture into it, so this machine needs no Docker.
pub(super) fn compose_prepare(source: DownloadSource) -> String {
    let compose_url = source.server_compose_url();
    format!(
        "# Download the compose file into a scanopy folder\nmkdir -p scanopy && cd scanopy\ncurl -fsSLO {compose_url}"
    )
}

/// Makes the scanopy folder, which `scanopy server download` fetches the binary install's files
/// into.
pub(super) const BINARY_PREPARE: &str =
    "# Make the scanopy folder the server's files go in\nmkdir -p scanopy";

/// Sets `ARCH` to the host's architecture as release assets name it.
const HOST_ARCH: &str = r#"ARCH="$(uname -m | sed 's/x86_64/amd64/;s/aarch64/arm64/')""#;

/// Loads the images the download step saved for the host's architecture and starts the stack
/// without pulling. A server installed from another folder stays there and takes the new daemon
/// files.
pub(super) fn compose_offline_install(
    settings: &NewSettings,
    stack: Option<&ComposeStack>,
) -> String {
    let to_folder = stack.map_or_else(String::new, |stack| {
        let folder = quote_bash(&stack.folder);
        let restore = stack.server_file().map_or_else(String::new, |file| {
            format!("[ -f {file} ] || cp \"$COPIED/{COMPOSE_FILE}\" {file}\n")
        });
        format!(
            "# Use the installed server's folder, with the new daemon files\nCOPIED=\"$PWD\"\ncd {folder}\n{restore}if [ -d \"$COPIED/{DAEMON_BUNDLE_FOLDER}\" ] && [ ! \"$COPIED\" -ef . ]; then rm -rf {DAEMON_BUNDLE_FOLDER} && cp -r \"$COPIED/{DAEMON_BUNDLE_FOLDER}\" .; fi\n"
        )
    });
    let compose = stack.map_or_else(new_compose, ComposeStack::command);
    format!(
        r#"# Load the saved images for this server's architecture
{HOST_ARCH}
docker load -i "scanopy-compose-images-$ARCH.tar"
{to_folder}{}"#,
        compose_start(settings, "", &compose, " --pull never")
    )
}

/// Creates the database, writes the env file and a systemd unit, and starts the server. Safe to
/// run again: the role's password is set to the one written. On an existing database, only the
/// env file and the unit.
fn binary_configure(settings: &NewSettings) -> String {
    let database = settings
        .local_password
        .as_deref()
        .map_or_else(String::new, local_database);
    let owner = "sudo chown scanopy:scanopy \"$NEW_SETTINGS\"\n";
    let write = write_settings(settings, NATIVE_ENV_FILE, owner, "sudo ");
    format!(
        r#"{database}{write}# Run the server as a systemd service
## PostgreSQL from postgresql.org names its service after the version
UNITS="$({POSTGRESQL_UNITS})"
sudo tee /etc/systemd/system/scanopy-server.service >/dev/null <<EOF
[Unit]
Description=Scanopy Server
After=network.target $UNITS

[Service]
Type=simple
User=scanopy
WorkingDirectory=/opt/scanopy
EnvironmentFile={NATIVE_ENV_FILE}
ExecStart=/opt/scanopy/scanopy-server
Restart=on-failure

[Install]
WantedBy=multi-user.target
EOF
sudo systemctl daemon-reload
sudo systemctl enable scanopy-server
## A server that already runs reads the settings and password above only when it restarts
sudo systemctl restart scanopy-server
# Wait up to 3 minutes for the server to start, then check it runs as "commercial"
{WAIT_FOR_SERVER}
{VERIFY_COMMAND}"#
    )
}

/// Prints the names of this host's PostgreSQL services. postgresql.org's packages put the version in
/// the name.
const POSTGRESQL_UNITS: &str = r#"systemctl list-unit-files --no-legend 'postgresql*.service' | awk '$1 !~ /@/ {print $1}' | xargs"#;

/// Ends each line the install adds to PostgreSQL's `pg_hba.conf`, which a purge removes.
pub(crate) const PG_HBA_MARK: &str = "# Added by scanopy server install";

/// Starts PostgreSQL and creates the scanopy database and its user, with `password`. The password
/// goes to psql on its input, since other users can read a running command's arguments.
fn local_database(password: &str) -> String {
    let sql_password = quote_bash(&password.replace('\'', "''"));
    let password = quote_bash(password);
    format!(
        r#"# Start PostgreSQL, then create the scanopy database and its user
## The user started one with another service name, such as postgresql.org's postgresql-17
if systemctl cat postgresql >/dev/null 2>&1; then sudo systemctl enable --now postgresql; fi
SQL_PASSWORD={sql_password}
## From /, since the postgres user can't open a folder in /root
(cd / && sudo -u postgres psql -Xv ON_ERROR_STOP=1 <<EOF
DO \$\$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'scanopy') THEN CREATE ROLE scanopy LOGIN; END IF; END \$\$;
ALTER ROLE scanopy PASSWORD '$SQL_PASSWORD';
EOF
)
(cd / && sudo -u postgres createdb --owner=scanopy scanopy 2>/dev/null) || true
HBA="$(cd / && sudo -u postgres psql -XAtc 'SHOW hba_file')"
if ! PGPASSWORD={password} psql -X -h localhost -U scanopy -d scanopy -c 'SELECT 1' >/dev/null 2>&1; then
# Let the scanopy user log in to PostgreSQL with its password, from this server only
## Rocky, RHEL and Fedora set PostgreSQL up to refuse every password. PostgreSQL uses the first line that matches
if ! sudo grep -qF '{PG_HBA_MARK}' "$HBA"; then
sudo cp -p "$HBA" "$HBA.before-scanopy"
sudo sed -i --follow-symlinks '1i host scanopy scanopy 127.0.0.1/32 md5 {PG_HBA_MARK}\nhost scanopy scanopy ::1/128 md5 {PG_HBA_MARK}' "$HBA"
echo "    Changed $HBA. The file as it was is $HBA.before-scanopy"
fi
## Also when an earlier run stopped before it
(cd / && sudo -u postgres psql -XAtc 'SELECT pg_reload_conf()' >/dev/null)
fi
"#
    )
}

pub(super) const BINARY_USER_AND_DIRS: &str = r#"# Create the scanopy user and folders
sudo useradd --system --home /opt/scanopy --shell /usr/sbin/nologin scanopy 2>/dev/null || true
sudo mkdir -p /opt/scanopy /etc/scanopy"#;

/// Debian and Ubuntu: installs PostgreSQL from apt. On an existing database, any Linux with
/// systemd.
pub(super) fn binary_install(
    settings: &NewSettings,
    source: DownloadSource,
    cli: &str,
    daemon: bool,
) -> String {
    let binary_url = source.server_binary_url();
    let daemon_step = if daemon {
        format!(
            "\n# Install the daemon that scans this host's networks, as a systemd service\nsudo {cli} daemon install {NATIVE_DAEMON_INSTALL}"
        )
    } else {
        String::new()
    };
    let (platform, postgres) = if settings.local_password.is_some() {
        (
            format!("## Debian or Ubuntu. Other distributions: {BINARY_GUIDE}"),
            "\n# Install PostgreSQL\nsudo apt-get update && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y postgresql",
        )
    } else {
        (
            "## Any Linux with systemd, on your existing PostgreSQL database".to_string(),
            "",
        )
    };
    format!(
        r#"{platform}
{BINARY_USER_AND_DIRS}
# Download the server binary for this machine's architecture
{HOST_ARCH}
## To a new file first, since Linux refuses to write over a program that is running
sudo curl -fsSL -o /opt/scanopy/scanopy-server.new "{binary_url}-$ARCH"
sudo chmod +x /opt/scanopy/scanopy-server.new
sudo mv -f /opt/scanopy/scanopy-server.new /opt/scanopy/scanopy-server
sudo chown -R scanopy:scanopy /opt/scanopy{postgres}
{}{daemon_step}"#,
        binary_configure(settings)
    )
}

/// Downloads PostgreSQL and its dependencies for `distro` on `arch` into `out`, in a container
/// of that release in this machine's own architecture, which asks apt for the server's, so no
/// emulation is needed. An empty package status makes apt resolve every dependency for the
/// server's architecture instead of counting the container's own packages. The release job runs
/// it for every release and architecture, and attaches the result.
pub(crate) fn postgresql_packages_script(
    distro: ServerDistro,
    arch: ServerArch,
    out: &str,
) -> String {
    let PackageSource { image, apt_sources } = distro.package_source(arch);
    let platform = arch.slug();
    let sources = apt_sources
        .iter()
        .map(|line| format!("\"{line}\""))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        r#"docker run --rm --platform "linux/$(docker info -f '{{{{.Architecture}}}}' | sed 's/x86_64/amd64/;s/aarch64/arm64/')" -v "{out}:/out" {image} sh -c 'printf "%s\n" {sources} > /tmp/sources.list && mkdir -p /tmp/parts && touch /tmp/status && O="-o APT::Architecture={platform} -o APT::Architectures={platform} -o Dir::State::Status=/tmp/status -o Dir::Etc::SourceList=/tmp/sources.list -o Dir::Etc::SourceParts=/tmp/parts" && apt-get $O update && apt-get $O install -y --download-only postgresql && cp /var/cache/apt/archives/*.deb /out'"#
    )
}

/// Installs PostgreSQL from the copied packages for the host's release, or checks the user installed
/// it, then the copied binary for the host's architecture. On an existing database, the binary
/// alone.
pub(super) fn binary_offline_install(settings: &NewSettings, daemon: bool) -> String {
    let daemon_step = if daemon {
        format!(
            "\n# Install the copied daemon, which scans this host's networks, as a systemd service\nchmod +x \"{DAEMON_BUNDLE_FOLDER}/scanopy-daemon-linux-$ARCH\"\nsudo \"./{DAEMON_BUNDLE_FOLDER}/scanopy-daemon-linux-$ARCH\" install {NATIVE_DAEMON_INSTALL}"
        )
    } else {
        String::new()
    };
    let postgresql = if settings.local_password.is_some() {
        format!("{}\n", install_copied_postgresql())
    } else {
        String::new()
    };
    format!(
        r#"{HOST_ARCH}
{postgresql}{BINARY_USER_AND_DIRS}
# Install the copied server binary, and the daemon files it gives daemon hosts when the download fetched them
sudo install -m 755 "scanopy-server-linux-$ARCH" /opt/scanopy/scanopy-server
if [ -d {DAEMON_BUNDLE_FOLDER} ]; then sudo rm -rf /opt/scanopy/{DAEMON_BUNDLE_FOLDER} && sudo cp -r {DAEMON_BUNDLE_FOLDER} /opt/scanopy/; fi
sudo chown -R scanopy:scanopy /opt/scanopy
{}{daemon_step}"#,
        binary_configure(settings)
    )
}

/// Installs PostgreSQL from the archive named after the host's release and architecture. On a
/// release without one, checks the user installed it.
fn install_copied_postgresql() -> String {
    format!(
        r#"# Install PostgreSQL from the copied packages for this server's OS release
. /etc/os-release
POSTGRESQL="scanopy-postgresql-$ID$(echo "$VERSION_ID" | tr -d .)-$ARCH.tar"
if [ -f "$POSTGRESQL" ]; then
## apt reads an index of the copied packages and nothing else, as root, since it can't reach its
## usual sources. It never removes a package, and upgrades one this server already has only when
## PostgreSQL can't be installed beside the version it has.
PACKAGES="$(mktemp -d)"
tar -xf "$POSTGRESQL" -C "$PACKAGES"
mkdir -p "$PACKAGES/lists/partial"
(cd "$PACKAGES" && for deb in *.deb; do
  dpkg-deb -f "$deb"
  printf 'Filename: ./%s\nSize: %s\nSHA256: %s\n\n' "$deb" "$(stat -c %s "$deb")" "$(sha256sum "$deb" | cut -d' ' -f1)"
done > Packages)
echo "deb [trusted=yes] file:$PACKAGES ./" > "$PACKAGES/sources.list"
APT=(-o Dir::Etc::SourceList="$PACKAGES/sources.list" -o Dir::Etc::SourceParts=/dev/null -o Dir::State::Lists="$PACKAGES/lists" -o APT::Sandbox::User=root)
sudo apt-get "${{APT[@]}}" -qq update
printf 'Package: *\nPin: origin ""\nPin-Priority: 99\n' > "$PACKAGES/keep-installed"
APT+=(-y --no-remove --no-install-recommends)
KEEP=(-o Dir::Etc::Preferences="$PACKAGES/keep-installed")
sudo apt-get "${{APT[@]}}" "${{KEEP[@]}}" --simulate install postgresql >/dev/null 2>&1 || KEEP=()
sudo DEBIAN_FRONTEND=noninteractive apt-get "${{APT[@]}}" ${{KEEP[@]+"${{KEEP[@]}}"}} install postgresql
rm -rf "$PACKAGES"
elif [ -z "$({POSTGRESQL_UNITS})" ]; then echo "Install PostgreSQL from your distribution's packages, then run this again: {BINARY_GUIDE}"; exit 1; fi"#
    )
}
