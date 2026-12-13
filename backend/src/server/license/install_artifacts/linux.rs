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
    daemon: bool,
    local_db: bool,
) -> String {
    let compose_url = source.server_compose_url();
    format!(
        "# Download the compose file into a scanopy folder\nmkdir -p scanopy && cd scanopy\ncurl -fsSLO {compose_url}\n{}",
        compose_start(env, "", daemon, local_db)
    )
}

/// Downloads the compose file and saves every image it names into one archive, for the server's
/// architecture rather than this machine's. Compose refuses to read the file without a license key
/// set, though nothing here uses it.
pub(super) fn compose_prepare(source: DownloadSource, arch: ServerArch, daemon: bool) -> String {
    let compose_url = source.server_compose_url();
    let platform = arch.slug();
    let profile = if daemon {
        format!("\n# Include the integrated daemon's image\nexport {DAEMON_PROFILE}")
    } else {
        String::new()
    };
    format!(
        r#"# Download the compose file into a scanopy folder
mkdir -p scanopy && cd scanopy
curl -fsSLO {compose_url}
# Pull the {platform} images and save them to {IMAGES_ARCHIVE}
## Compose reads the file only with a license key set, and any value works for this step.
export SCANOPY_LICENSE_KEY=unused{profile}
DOCKER_DEFAULT_PLATFORM=linux/{platform} docker compose -f {COMPOSE_FILE} pull
docker save -o {IMAGES_ARCHIVE} $(docker compose -f {COMPOSE_FILE} config --images)
{}"#,
        cli_download(source, arch)
    )
}

/// Downloads the `scanopy` CLI for the server's architecture into the folder, which installs the
/// server from it.
fn cli_download(source: DownloadSource, arch: ServerArch) -> String {
    format!(
        "# Download the scanopy CLI the server installs with\ncurl -fsSL -o scanopy \"{}-{}\" && chmod +x scanopy",
        source.cli_url(),
        arch.slug()
    )
}

/// Finds the latest release from GitHub's redirect, which needs no API token, into `$TAG`. The
/// server binary and images come from `latest` at the same moment, so the bundle matches the
/// server, and the server reports any mismatch.
pub(super) const RESOLVE_LATEST_TAG: &str = "# Find the latest release, which the daemon files are downloaded for\nTAG=\"$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/scanopy/scanopy/releases/latest | sed 's#.*/##')\"";

/// Downloads the daemon bundle for the latest release into `daemon-bundle`, for the server to
/// give daemon hosts with no internet access.
pub(super) fn daemon_bundle() -> String {
    format!("{RESOLVE_LATEST_TAG}\n{}", daemon_bundle_download("$TAG"))
}

/// Stops the offline install when it runs outside the folder the download step created, which
/// holds `marker`. Every later step reads files from that folder.
pub(super) fn copied_folder_check(marker: &str) -> String {
    format!(
        r#"# Check this runs inside the scanopy folder you copied over
[ -f {marker} ] || {{ echo "Run this inside the scanopy folder you copied over: cd into it, then run the command again."; exit 1; }}"#
    )
}

/// Loads the images the download step saved and starts the stack without pulling.
pub(super) fn compose_offline_install(
    env: &str,
    arch: ServerArch,
    daemon: bool,
    local_db: bool,
) -> String {
    let uname = arch.uname();
    format!(
        r#"{}
# Check the images were downloaded for this server's architecture
if [ "$(uname -m)" != "{uname}" ]; then echo "This server is $(uname -m). Pick that architecture in the Scanopy setup and run the download again."; else
# Load the saved images
docker load -i {IMAGES_ARCHIVE}
{}
fi"#,
        copied_folder_check(COMPOSE_FILE),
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
sudo systemctl enable --now scanopy-server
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
    daemon: bool,
    local_db: bool,
) -> String {
    let binary_url = source.server_binary_url();
    let daemon_step = if daemon {
        format!(
            "\n# Install the daemon that scans this host's networks, as a systemd service\nsudo scanopy daemon install {NATIVE_DAEMON_INSTALL}"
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
ARCH="$(uname -m | sed 's/x86_64/amd64/;s/aarch64/arm64/')"
sudo curl -fsSL -o /opt/scanopy/scanopy-server "{binary_url}-$ARCH"
sudo chmod +x /opt/scanopy/scanopy-server
sudo chown -R scanopy:scanopy /opt/scanopy{postgres}
{}{daemon_step}"#,
        binary_configure(env, local_db)
    )
}

/// Downloads the server binary for the server's architecture and, on a Debian or Ubuntu release,
/// PostgreSQL's packages for it. The packages come from a container of that release, so this
/// machine can run any OS. The container runs in this machine's own architecture and asks apt for
/// the server's, so no emulation is needed. An empty package status makes apt resolve every
/// dependency for the server's architecture instead of counting the container's own packages. On
/// an existing database, the binary alone.
pub(super) fn binary_prepare(
    source: DownloadSource,
    arch: ServerArch,
    distro: ServerDistro,
    daemon: bool,
    local_db: bool,
) -> String {
    let binary_url = source.server_binary_url();
    let platform = arch.slug();
    let daemon_download = if daemon {
        format!(
            "\n# Download the integrated daemon\ncurl -fsSL -o scanopy-daemon \"{}-{platform}\"",
            source.daemon_binary_url()
        )
    } else {
        String::new()
    };
    let copy = cli_download(source, arch);
    match distro.packaged(arch).filter(|_| local_db) {
        Some(PackagedRelease {
            image, apt_sources, ..
        }) => {
            let sources = apt_sources
                .iter()
                .map(|line| format!("\"{line}\""))
                .collect::<Vec<_>>()
                .join(" ");
            format!(
                r#"# Download the server binary and PostgreSQL for {platform} {image} into a scanopy folder
mkdir -p scanopy/postgresql && cd scanopy
curl -fsSL -o scanopy-server "{binary_url}-{platform}"{daemon_download}
# Download PostgreSQL and its dependencies for {platform} {image}, in a container in this machine's own architecture
docker run --rm --platform "linux/$(docker info -f '{{{{.Architecture}}}}' | sed 's/x86_64/amd64/;s/aarch64/arm64/')" -v "$PWD/postgresql:/out" {image} sh -c 'printf "%s\n" {sources} > /tmp/sources.list && mkdir -p /tmp/parts && touch /tmp/status && O="-o APT::Architecture={platform} -o APT::Architectures={platform} -o Dir::State::Status=/tmp/status -o Dir::Etc::SourceList=/tmp/sources.list -o Dir::Etc::SourceParts=/tmp/parts" && apt-get $O update && apt-get $O install -y --download-only postgresql && cp /var/cache/apt/archives/*.deb /out'
{copy}"#
            )
        }
        None => format!(
            r#"# Download the {platform} server binary into a scanopy folder
mkdir -p scanopy && cd scanopy
curl -fsSL -o scanopy-server "{binary_url}-{platform}"{daemon_download}
{copy}"#
        ),
    }
}

/// Installs PostgreSQL from the copied packages, or checks the user installed it, then the copied
/// binary. Stops before changing anything when the server isn't the architecture and release the
/// files were downloaded for. On an existing database, the binary alone.
pub(super) fn binary_offline_install(
    env: &str,
    arch: ServerArch,
    distro: ServerDistro,
    daemon: bool,
    local_db: bool,
) -> String {
    let uname = arch.uname();
    let daemon_step = if daemon {
        format!(
            "\n# Install the copied daemon, which scans this host's networks, as a systemd service\nchmod +x scanopy-daemon\nsudo ./scanopy-daemon install {NATIVE_DAEMON_INSTALL}"
        )
    } else {
        String::new()
    };
    let checks = match distro.packaged(arch).filter(|_| local_db) {
        Some(PackagedRelease { os_release, .. }) => format!(
            r#"# Check the files were downloaded for this server's architecture and OS
. /etc/os-release
if [ "$(uname -m)" != "{uname}" ] || [ "$ID $VERSION_ID" != "{os_release}" ]; then echo "This server is $(uname -m) on $PRETTY_NAME. Pick those in the Scanopy setup and run the download again."; else
# Install PostgreSQL from the copied packages
## Skips any package this server already has, so nothing installed is upgraded or removed. apt
## reads only the copied files, as root, since it can't reach its usual sources and its _apt user
## can't read a folder in /root.
PACKAGES=()
for deb in ./postgresql/*.deb; do
  dpkg-query -W -f='${{Status}}' "$(dpkg-deb -f "$deb" Package)" 2>/dev/null | grep -q 'ok installed' || PACKAGES+=("$deb")
done
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -o Dir::Etc::SourceList=/dev/null -o Dir::Etc::SourceParts=/dev/null -o APT::Sandbox::User=root "${{PACKAGES[@]}}""#
        ),
        None if !local_db => format!(
            r#"# Check the binary was downloaded for this server's architecture
if [ "$(uname -m)" != "{uname}" ]; then echo "This server is $(uname -m). Pick that architecture in the Scanopy setup and run the download again."; else"#
        ),
        None => format!(
            r#"# Check the binary was downloaded for this server's architecture, and PostgreSQL is installed
if [ "$(uname -m)" != "{uname}" ]; then echo "This server is $(uname -m). Pick that architecture in the Scanopy setup and run the download again."; elif ! command -v psql >/dev/null; then echo "Install PostgreSQL from your distribution's packages, then run this again: {BINARY_GUIDE}"; else"#
        ),
    };
    format!(
        r#"{}
{checks}
{BINARY_USER_AND_DIRS}
# Install the copied server binary, and the daemon files it gives daemon hosts when the download fetched them
sudo install -m 755 scanopy-server /opt/scanopy/scanopy-server
if [ -d {DAEMON_BUNDLE_FOLDER} ]; then sudo rm -rf /opt/scanopy/{DAEMON_BUNDLE_FOLDER} && sudo cp -r {DAEMON_BUNDLE_FOLDER} /opt/scanopy/; fi
sudo chown -R scanopy:scanopy /opt/scanopy
{}{daemon_step}
fi"#,
        copied_folder_check("scanopy-server"),
        binary_configure(env, local_db)
    )
}
