//! The Linux install commands: bash, run under `in_bash`, with systemd and apt for the binary.

use super::*;

/// Writes `.env` and starts the stack. A second run keeps the database password the volume was
/// created with, because PostgreSQL reads it only on the first start. With the integrated daemon,
/// `.env` turns on its profile. On an existing database, `.env` turns the file's PostgreSQL off
/// and the server's database URL points at that database.
pub(super) fn compose_start(env: &str, up_flags: &str, daemon: bool, local_db: bool) -> String {
    let profile = if daemon {
        format!("\n{DAEMON_PROFILE}")
    } else {
        String::new()
    };
    let (password, database) = if local_db {
        (
            format!(
                "# Generate a database password, or keep the one from an earlier run\nDB_PASSWORD=\"$(sed -n 's/^{POSTGRES_PASSWORD_VAR}=//p' .env 2>/dev/null || true)\"\n[ -n \"$DB_PASSWORD\" ] || DB_PASSWORD=\"$({GENERATE_PASSWORD})\"\n"
            ),
            format!("{POSTGRES_PASSWORD_VAR}=$DB_PASSWORD"),
        )
    } else {
        (String::new(), format!("{POSTGRES_REPLICAS_VAR}=0"))
    };
    format!(
        r#"{password}# Write your settings and license key to .env
cat > .env <<EOF
{env}
{database}{profile}
EOF
chmod 600 .env
# Start Scanopy
docker compose -f {COMPOSE_FILE} up -d{up_flags}
# Wait up to 3 minutes for the server to start, then check it runs as "commercial"
{WAIT_FOR_SERVER}
{VERIFY_COMMAND}"#
    )
}

/// Run in an empty directory, or again in the same one.
pub(super) fn compose_install(
    env: &str,
    source: DownloadSource,
    folder: &str,
    daemon: bool,
    local_db: bool,
) -> String {
    format!(
        "{}\n{}",
        compose_prepare(source, folder),
        compose_start(env, "", daemon, local_db)
    )
}

/// Downloads the compose file into `folder`. `scanopy server download` then fetches the
/// images and the CLI for every architecture into it, so this machine needs no Docker.
pub(super) fn compose_prepare(source: DownloadSource, folder: &str) -> String {
    let compose_url = source.server_compose_url();
    format!(
        "# Download the compose file into a scanopy folder\nmkdir -p {folder} && cd {folder}\ncurl -fsSLO {compose_url}"
    )
}

/// Makes the scanopy folder, which `scanopy server download` fetches the binary install's files
/// into.
pub(super) const BINARY_PREPARE: &str =
    "# Make the scanopy folder the server's files go in\nmkdir -p scanopy";

/// Sets `ARCH` to the host's architecture as release assets name it.
const HOST_ARCH: &str = r#"ARCH="$(uname -m | sed 's/x86_64/amd64/;s/aarch64/arm64/')""#;

/// Loads the images the download step saved for the host's architecture and starts the stack
/// without pulling. A server installed from another `folder` takes the new files there, where its
/// `.env` and data are.
pub(super) fn compose_offline_install(
    env: &str,
    folder: Option<&str>,
    daemon: bool,
    local_db: bool,
) -> String {
    let to_folder = folder.map_or_else(String::new, |folder| {
        format!(
            "# Copy the new files to the installed server's folder\ncp {COMPOSE_FILE} {folder}/\nif [ -d {DAEMON_BUNDLE_FOLDER} ]; then rm -rf {folder}/{DAEMON_BUNDLE_FOLDER} && cp -r {DAEMON_BUNDLE_FOLDER} {folder}/; fi\ncd {folder}\n"
        )
    });
    format!(
        r#"# Load the saved images for this server's architecture
{HOST_ARCH}
docker load -i "scanopy-compose-images-$ARCH.tar"
{to_folder}{}"#,
        compose_start(env, " --pull never", daemon, local_db)
    )
}

/// Creates the database, writes the env file and a systemd unit, and starts the server. Safe to
/// run again: the role's password is reset to the one written. On an existing database, only the
/// env file and the unit.
pub(super) fn binary_configure(env: &str, local_db: bool) -> String {
    let database = if local_db {
        local_database()
    } else {
        String::new()
    };
    format!(
        r#"{database}# Write your settings and license key to {NATIVE_ENV_FILE}
sudo tee {NATIVE_ENV_FILE} >/dev/null <<EOF
{env}
EOF
sudo chown scanopy:scanopy {NATIVE_ENV_FILE}
sudo chmod 600 {NATIVE_ENV_FILE}
# Run the server as a systemd service
sudo tee /etc/systemd/system/scanopy-server.service >/dev/null <<'EOF'
[Unit]
Description=Scanopy Server
After=network.target postgresql.service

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

/// Starts PostgreSQL and creates the scanopy database and its user, with a generated password.
pub(super) fn local_database() -> String {
    format!(
        r#"# Start PostgreSQL, then create the scanopy database and its user with a generated password
sudo systemctl enable --now postgresql
DB_PASSWORD="$({GENERATE_PASSWORD})"
## From /, since the postgres user can't open a folder in /root
(cd / && sudo -u postgres psql -v ON_ERROR_STOP=1 -c "DO \$\$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'scanopy') THEN CREATE ROLE scanopy LOGIN; END IF; END \$\$" -c "ALTER ROLE scanopy PASSWORD '$DB_PASSWORD'")
(cd / && sudo -u postgres createdb --owner=scanopy scanopy 2>/dev/null) || true
"#
    )
}

pub(super) const BINARY_USER_AND_DIRS: &str = r#"# Create the scanopy user and folders
sudo useradd --system --home /opt/scanopy --shell /usr/sbin/nologin scanopy 2>/dev/null || true
sudo mkdir -p /opt/scanopy /etc/scanopy"#;

/// Debian and Ubuntu: installs PostgreSQL from apt. On an existing database, any Linux with
/// systemd.
pub(super) fn binary_install(
    env: &str,
    source: DownloadSource,
    cli: &str,
    daemon: bool,
    local_db: bool,
) -> String {
    let binary_url = source.server_binary_url();
    let daemon_step = if daemon {
        format!(
            "\n# Install the daemon that scans this host's networks, as a systemd service\nsudo {cli} daemon install {NATIVE_DAEMON_INSTALL}"
        )
    } else {
        String::new()
    };
    let (platform, postgres) = if local_db {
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
        binary_configure(env, local_db)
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
pub(super) fn binary_offline_install(env: &str, daemon: bool, local_db: bool) -> String {
    let daemon_step = if daemon {
        format!(
            "\n# Install the copied daemon, which scans this host's networks, as a systemd service\nchmod +x \"{DAEMON_BUNDLE_FOLDER}/scanopy-daemon-linux-$ARCH\"\nsudo \"./{DAEMON_BUNDLE_FOLDER}/scanopy-daemon-linux-$ARCH\" install {NATIVE_DAEMON_INSTALL}"
        )
    } else {
        String::new()
    };
    let postgresql = if local_db {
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
        binary_configure(env, local_db)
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
elif ! systemctl cat postgresql >/dev/null 2>&1; then echo "Install PostgreSQL from your distribution's packages, then run this again: {BINARY_GUIDE}"; exit 1; fi"#
    )
}
