//! Server-side assembly of daemon install artifacts.
//!
//! The server is the single source of truth for the install command — it knows its own public
//! URL and the canonical flag format, so the UI/MCP/email don't each re-derive them. This is a
//! pure builder: it never mints or persists anything. The daemon's api key is emitted as the
//! [`API_KEY_PLACEHOLDER`] and the frontend substitutes the plaintext it holds from the
//! provision response (the plaintext exists only at mint time, and is never stored for
//! DaemonPoll). The MSI is a static release asset the UI links to directly; only its per-daemon
//! pre-fill filename ([`encode_msi_filename`], no secret) is built here.

use base64ct::{Base64UrlUnpadded, Encoding};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::base::{Daemon, DaemonMode, DaemonOs};
use super::version::{
    expects_installer_cli, installed_by_install_engine, own_version, persists_docker_config,
};
use crate::daemon::shared::config::{DOCKER_CONFIG_DIR, DaemonArgs};
use crate::server::billing::types::base::BillingPlan;
use crate::server::config::{AppState, DeploymentType, get_deployment_type};
use crate::server::credentials::r#impl::mapping::IntegrationTarget;
use crate::server::license::service::self_hosted_plan;

mod bundle;
pub use bundle::{
    CopiedFolderDownload, DAEMON_BUNDLE_FOLDER, DAEMON_BUNDLE_ROUTE, DAEMON_BUNDLE_VERSION_FILE,
    DaemonBundleContents, DaemonBundleFile, DaemonBundleStatus, DaemonDownload, daemon_bundle_dir,
    daemon_image, refuse_daemon_bundle, serve_bundle_file,
};
mod npm;
pub use npm::{CliSource, ShellCommands};

/// The `install.sh` one-liner that fetches + runs the Unix installer bootstrap. On its own the
/// script downloads from GitHub; [`DownloadSource::Scarf`] appends `--gateway`.
const UNIX_INSTALL_SCRIPT: &str = "bash -c \"$(curl -fsSL https://raw.githubusercontent.com/scanopy/scanopy/refs/heads/main/install.sh)\"";
/// The `scanopy` installer CLI's bootstrap scripts, through get.scanopy.net or from GitHub.
const CLI_SH_GATEWAY: &str = "curl -fsSL https://get.scanopy.net/latest/cli.sh";
const CLI_SH_GITHUB: &str =
    "curl -fsSL https://github.com/scanopy/scanopy/releases/latest/download/cli.sh";
/// How a command runs the installed CLI.
pub(crate) const UNIX_CLI: &str = "sudo scanopy";
pub(crate) const WINDOWS_CLI: &str = "& \"$env:ProgramFiles\\Scanopy\\scanopy.exe\"";
/// How a command runs the installed daemon.
pub(crate) const UNIX_DAEMON: &str = "sudo scanopy-daemon";
pub(crate) const WINDOWS_DAEMON: &str = "& \"$env:ProgramFiles\\Scanopy\\scanopy-daemon.exe\"";
const CLI_PS1_GATEWAY: &str = "https://get.scanopy.net/latest/cli.ps1";
const CLI_PS1_GITHUB: &str = "https://github.com/scanopy/scanopy/releases/latest/download/cli.ps1";
/// Windows daemon exe through the Scarf gateway, which counts the download and redirects to the
/// GitHub release asset.
const WINDOWS_EXE_SCARF_URL: &str =
    "https://get.scanopy.net/latest/scanopy-daemon-windows-amd64.exe";
/// The same exe straight from GitHub, for when Scarf is down or blocked.
const WINDOWS_EXE_GITHUB_URL: &str =
    "https://github.com/scanopy/scanopy/releases/latest/download/scanopy-daemon-windows-amd64.exe";
/// The signed Windows MSI release asset. A static GitHub asset URL — the UI hardcodes it as a
/// const rather than the server sending it per-provision (it's the same for every tenant). Kept
/// here for reuse by any server-side MSI tooling; only the per-daemon [`encode_msi_filename`]
/// name is tenant-specific and travels in the provision response.
pub const WINDOWS_MSI_URL: &str =
    "https://github.com/scanopy/scanopy/releases/latest/download/scanopy-daemon-windows-amd64.msi";
/// The MSI through the Scarf gateway. Requested only to count a download; the bytes come from
/// [`WINDOWS_MSI_URL`].
pub const WINDOWS_MSI_SCARF_URL: &str =
    "https://get.scanopy.net/latest/scanopy-daemon-windows-amd64.msi";
/// The daemon image, pulled through the Scarf gateway in front of GHCR.
const DAEMON_IMAGE_SCARF_REPO: &str = "docker.scanopy.net/scanopy/scanopy/daemon";
/// The daemon image straight from GHCR.
const DAEMON_IMAGE_GHCR_REPO: &str = "ghcr.io/scanopy/scanopy/daemon";
/// Compose comment above a Scarf image line, for when Scarf is down or blocked.
const DOCKER_PULL_HELP: &str = "# Pull fails? https://scanopy.net/docs/troubleshooting/daemon-setup/#docker-pull-or-download-fails";
/// Above the image line when the image comes from the server's bundle. The name carries the
/// registry the download step saved it from, though compose never contacts it.
const DOCKER_LOADED_IMAGE_NOTE: &str = "# docker load put this image on the host. pull_policy: never\n# keeps compose from downloading it, so the registry in its name is never contacted.";
/// The folder the Docker install command writes its compose file into.
pub(crate) const DOCKER_INSTALL_DIR: &str = "scanopy-daemon";
/// Ends the compose file's heredoc inside the Docker install command.
const COMPOSE_END: &str = "SCANOPY_COMPOSE";

/// Where generated commands download the daemon from. Scarf counts downloads for Scanopy Cloud
/// and commercial self-hosted servers; a Community Edition server downloads from GitHub and GHCR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadSource {
    Scarf,
    Github,
}

impl From<&BillingPlan> for DownloadSource {
    fn from(plan: &BillingPlan) -> Self {
        match plan {
            BillingPlan::Community(_) => Self::Github,
            BillingPlan::Free(_)
            | BillingPlan::Starter(_)
            | BillingPlan::Pro(_)
            | BillingPlan::Team(_)
            | BillingPlan::Business(_)
            | BillingPlan::Enterprise(_)
            | BillingPlan::Demo(_)
            | BillingPlan::CommercialSelfHosted(_)
            | BillingPlan::SelfHostedStandard(_)
            | BillingPlan::SelfHostedPlus(_) => Self::Scarf,
        }
    }
}

impl DownloadSource {
    /// The source for this server. Every Cloud org gets Scarf. A self-hosted server with
    /// `SCANOPY_DISABLE_DOWNLOAD_GATEWAY` set gets GitHub. Otherwise a self-hosted server's orgs
    /// all carry the plan its license last granted (Community when it never held a valid
    /// license), so that plan decides.
    pub async fn for_server(state: &AppState) -> Self {
        if get_deployment_type(&state.config) == DeploymentType::Cloud {
            return Self::Scarf;
        }
        if state.config.disable_download_gateway {
            return Self::Github;
        }
        (&self_hosted_plan(state.services.license_service.as_deref()).await).into()
    }

    /// Installs the `scanopy` CLI to `/usr/local/bin`.
    pub(crate) fn unix_cli_bootstrap(self) -> String {
        match self {
            Self::Scarf => format!("{CLI_SH_GATEWAY} | sudo sh"),
            Self::Github => format!("{CLI_SH_GITHUB} | sudo sh -s -- --no-download-gateway"),
        }
    }

    /// Installs the `scanopy` CLI to `%ProgramFiles%\Scanopy`. `Stop` halts the command when no
    /// download source answers.
    pub(crate) fn windows_cli_bootstrap(self) -> String {
        match self {
            Self::Scarf => format!("$ErrorActionPreference = 'Stop'; irm {CLI_PS1_GATEWAY} | iex"),
            Self::Github => format!(
                "$ErrorActionPreference = 'Stop'; $env:SCANOPY_NO_DOWNLOAD_GATEWAY = '1'; irm {CLI_PS1_GITHUB} | iex"
            ),
        }
    }

    /// `scanopy daemon <subcommand>`, downloading from GitHub only without the gateway.
    fn cli_daemon(self, cli: &str, subcommand: &str) -> String {
        format!("{cli} {}", self.daemon_args(subcommand))
    }

    fn daemon_args(self, subcommand: &str) -> String {
        match self {
            Self::Scarf => format!("daemon {subcommand}"),
            Self::Github => format!("daemon {subcommand} --no-download-gateway"),
        }
    }

    /// Installs the `scanopy` CLI, then runs `scanopy daemon install` with `flags`.
    fn unix_cli_install(self, flags: &str) -> String {
        format!(
            "{} && {} {flags}",
            self.unix_cli_bootstrap(),
            self.cli_daemon(UNIX_CLI, "install")
        )
    }

    /// The PowerShell counterpart of [`Self::unix_cli_install`].
    fn windows_cli_install(self, flags: &str) -> String {
        format!(
            "{}; {} {flags}",
            self.windows_cli_bootstrap(),
            self.cli_daemon(WINDOWS_CLI, "install")
        )
    }

    fn unix_install_script(self) -> String {
        match self {
            // `install.sh` lands in `$0`, so `--gateway` reaches the script as `$1`.
            Self::Scarf => format!("{UNIX_INSTALL_SCRIPT} install.sh --gateway"),
            Self::Github => UNIX_INSTALL_SCRIPT.to_string(),
        }
    }

    /// The compose `image:` line for `tag`, with the pull help above it on Scarf.
    fn daemon_image_lines(self, tag: &str) -> Vec<String> {
        match self {
            Self::Scarf => vec![
                DOCKER_PULL_HELP.to_string(),
                format!("image: {DAEMON_IMAGE_SCARF_REPO}:{tag}"),
            ],
            Self::Github => vec![format!("image: {DAEMON_IMAGE_GHCR_REPO}:{tag}")],
        }
    }

    /// PowerShell that downloads the Windows exe to `out_file`. Through Scarf it falls back to
    /// GitHub. Every request stops on error, so a caller running under
    /// `$ErrorActionPreference = 'Stop'` halts when no source answers.
    pub(crate) fn windows_exe_download(self, out_file: &str) -> String {
        self.windows_download(WINDOWS_EXE_SCARF_URL, WINDOWS_EXE_GITHUB_URL, out_file)
    }

    /// PowerShell that downloads a release asset to `out_file`, from `scarf_url` with a fallback
    /// to `github_url`, or from `github_url` alone.
    pub(crate) fn windows_download(
        self,
        scarf_url: &str,
        github_url: &str,
        out_file: &str,
    ) -> String {
        match self {
            Self::Scarf => format!(
                "try {{ Invoke-WebRequest -Uri \"{scarf_url}\" -OutFile \"{out_file}\" -ErrorAction Stop }} \
                 catch {{ Write-Host \"get.scanopy.net unreachable, downloading from GitHub\"; \
                 Invoke-WebRequest -Uri \"{github_url}\" -OutFile \"{out_file}\" -ErrorAction Stop }}"
            ),
            Self::Github => format!(
                "Invoke-WebRequest -Uri \"{github_url}\" -OutFile \"{out_file}\" -ErrorAction Stop"
            ),
        }
    }
}

impl From<DownloadSource> for DaemonDownload {
    fn from(source: DownloadSource) -> Self {
        Self::Internet(source)
    }
}

/// Where the install engine places the daemon binary on Linux, macOS and FreeBSD, and where
/// `install.sh` puts it.
const UNIX_BIN: &str = "/usr/local/bin/scanopy-daemon";
/// Where the offline Docker load step saves the image archive before loading it.
const DOCKER_IMAGE_ARCHIVE: &str = "scanopy-daemon-image.tar";
/// Defines `[ScanopyDownload]::TrustAnyCertificate()`, which lets Windows PowerShell 5.1's
/// `Invoke-WebRequest` accept any certificate until the callback is cleared. .NET calls the callback
/// on a thread that can't run a PowerShell script block, so it is compiled.
const WINDOWS_POWERSHELL_TRUST_TYPE: &str = "Add-Type 'public static class ScanopyDownload { public static void TrustAnyCertificate() { System.Net.ServicePointManager.ServerCertificateValidationCallback = (sender, certificate, chain, errors) => true; } }'";
/// Offers TLS 1.2 in Windows PowerShell 5.1, which on Windows Server 2016 does so only when told to.
/// Later versions report 0, which leaves the choice to Windows, and adding TLS 1.2 to that would
/// rule out TLS 1.3.
const WINDOWS_POWERSHELL_OFFER_TLS12: &str = "if ([Net.ServicePointManager]::SecurityProtocol -ne 0) { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12 }";

impl DaemonDownload {
    /// `-k` for curl when the daemon accepts the server's self-signed certificate.
    fn curl_insecure(insecure: bool) -> &'static str {
        if insecure { " -k" } else { "" }
    }

    /// The Unix install. From the internet, the `scanopy` CLI downloads and installs the daemon.
    /// From the server, the downloaded daemon binary installs itself.
    fn unix_install(&self, os: DaemonOs, flags: &str, insecure: bool) -> String {
        match self {
            Self::Internet(source) => source.unix_cli_install(flags),
            Self::Server { url, .. } => format!(
                "curl -fsSL{} -o scanopy-daemon \"{}\" && chmod +x scanopy-daemon && sudo ./scanopy-daemon install {flags}",
                Self::curl_insecure(insecure),
                Self::file_url(url, &bundle::unix_binary_for_host(os)),
            ),
            Self::Folder { .. } => {
                let binary = bundle::unix_binary_in_folder(os);
                format!(
                    "{} && chmod +x \"{binary}\" && sudo \"./{binary}\" install {flags}",
                    bundle::folder_arch_shell()
                )
            }
        }
    }

    /// The upgrade's download step: the new binary in place of the old one.
    fn unix_upgrade_download(&self, os: DaemonOs) -> String {
        match self {
            Self::Internet(source) => source.unix_install_script(),
            // Downloaded beside the running binary and renamed over it, as install.sh does, so a
            // running daemon keeps its open file.
            Self::Server { url, .. } => format!(
                "sudo curl -fsSL -o {UNIX_BIN}.new \"{}\" && sudo chmod +x {UNIX_BIN}.new && sudo mv -f {UNIX_BIN}.new {UNIX_BIN}",
                Self::file_url(url, &bundle::unix_binary_for_host(os)),
            ),
            Self::Folder { .. } => format!(
                "{} && sudo cp \"{DAEMON_BUNDLE_FOLDER}/{}\" {UNIX_BIN}.new && sudo chmod +x {UNIX_BIN}.new && sudo mv -f {UNIX_BIN}.new {UNIX_BIN}",
                bundle::folder_arch_shell(),
                bundle::unix_binary_in_folder(os),
            ),
        }
    }

    /// The Windows install. From the internet, the `scanopy` CLI downloads and installs the daemon.
    /// From the server, the downloaded daemon exe installs itself. It goes to the temporary folder,
    /// since an administrator PowerShell starts in System32. `Stop` halts before `install` when that
    /// folder can't be opened or no download source answers.
    fn windows_install(&self, flags: &str, insecure: bool) -> String {
        match self {
            Self::Internet(source) => source.windows_cli_install(flags),
            Self::Server { .. } => format!(
                "$ErrorActionPreference = 'Stop'; Set-Location $env:TEMP; {}; .\\scanopy-daemon-windows-amd64.exe install {flags}",
                self.windows_exe_download("scanopy-daemon-windows-amd64.exe", insecure),
            ),
            Self::Folder { .. } => format!(
                "$ErrorActionPreference = 'Stop'; .\\{} install {flags}",
                DaemonBundleFile::WindowsExe
            ),
        }
    }

    /// `download`, an `Invoke-WebRequest` command, without the certificate check. PowerShell 6 and
    /// later has a switch for it. Windows PowerShell 5.1 has none, and Windows Server 2016 has no
    /// `curl.exe` to use in its place.
    fn powershell_insecure(download: &str) -> String {
        format!(
            "if ($PSVersionTable.PSVersion.Major -ge 6) {{ {download} -SkipCertificateCheck }} \
             else {{ {WINDOWS_POWERSHELL_TRUST_TYPE}; {WINDOWS_POWERSHELL_OFFER_TLS12}; \
             [ScanopyDownload]::TrustAnyCertificate(); \
             try {{ {download} }} \
             finally {{ [Net.ServicePointManager]::ServerCertificateValidationCallback = $null }} }}"
        )
    }

    /// PowerShell that downloads the Windows exe to `out_file`.
    fn windows_exe_download(&self, out_file: &str, insecure: bool) -> String {
        match self {
            Self::Internet(source) => source.windows_exe_download(out_file),
            Self::Server { url, .. } => {
                let download = format!(
                    "Invoke-WebRequest -Uri \"{}\" -OutFile \"{out_file}\" -ErrorAction Stop",
                    Self::file_url(url, &DaemonBundleFile::WindowsExe.to_string()),
                );
                if insecure {
                    Self::powershell_insecure(&download)
                } else {
                    download
                }
            }
            Self::Folder { .. } => format!(
                "Copy-Item \"{DAEMON_BUNDLE_FOLDER}\\{}\" \"{out_file}\" -ErrorAction Stop",
                DaemonBundleFile::WindowsExe
            ),
        }
    }

    /// The compose `image:` lines. From the internet, the image is `internet_tag`. From the server,
    /// it is the bundle's version, which `docker load` put on the host, and compose never pulls.
    fn daemon_image_lines(&self, internet_tag: &str) -> Vec<String> {
        match self {
            Self::Internet(source) => source.daemon_image_lines(internet_tag),
            Self::Server { version, .. } | Self::Folder { version, .. } => vec![
                DOCKER_LOADED_IMAGE_NOTE.to_string(),
                format!("image: {DAEMON_IMAGE_GHCR_REPO}:v{version}"),
                "pull_policy: never".to_string(),
            ],
        }
    }

    /// From the server: the MSI's path on it, which the browser resolves against its own origin.
    fn msi_download_path(&self) -> Option<String> {
        match self {
            Self::Internet(_) | Self::Folder { .. } => None,
            Self::Server { .. } => Some(format!(
                "{DAEMON_BUNDLE_ROUTE}/{}",
                DaemonBundleFile::WindowsMsi
            )),
        }
    }

    /// Loads the daemon image for this host's architecture, from the server or the copied folder,
    /// with the comment line that says which. `None` from the internet, where compose pulls it.
    /// Runs in the daemon's compose folder, next to the copied `daemon-bundle` folder.
    fn docker_load(&self, insecure: bool) -> Option<String> {
        match self {
            Self::Internet(_) => None,
            Self::Folder { .. } => Some(format!(
                "# Load the daemon image from the copied {DAEMON_BUNDLE_FOLDER} folder\n{} && docker load -i \"../{DAEMON_BUNDLE_FOLDER}/{}\"",
                bundle::folder_arch_shell(),
                bundle::image_in_folder(),
            )),
            Self::Server { url, .. } => Some(format!(
                "# Load the daemon image from your Scanopy server\ncurl -fsSL{} -o {DOCKER_IMAGE_ARCHIVE} \"{}\" && docker load -i {DOCKER_IMAGE_ARCHIVE} && rm -f {DOCKER_IMAGE_ARCHIVE}",
                Self::curl_insecure(insecure),
                Self::file_url(url, &bundle::image_for_host()),
            )),
        }
    }
}

/// The docker install method.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DockerInstall {
    /// The `docker-compose.yml` for a first install. `None` for a reconfigure: the operator keeps
    /// their own compose and swaps in `env`, rather than replacing the whole file.
    pub compose: Option<String>,
    /// One command for a first install: writes `compose` into a `scanopy-daemon` folder and starts
    /// it, loading the image from the server first when it comes from the bundle. `None` for a
    /// reconfigure.
    pub command: Option<String>,
    /// The `SCANOPY_*` environment variables (`KEY=value`) this daemon is configured with. For a
    /// reconfigure these are exactly the vars that changed, so the UI can show them as a swap-in.
    pub env: Vec<String>,
}

/// The Windows MSI install method. The MSI itself is a static release asset the UI links to; only
/// the per-daemon pre-fill data is tenant-specific.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MsiInstall {
    /// Filename encoding this daemon's non-secret config. Save or rename the downloaded MSI to
    /// this name to pre-fill the installer — parse-filename.js decodes it. The api key is never
    /// encoded. Renaming a signed MSI doesn't affect its signature.
    pub filename: String,
    /// Config keys that did not fit in `filename` (a filename is capped at 255 characters). Empty
    /// for any ordinary config. The MSI falls back to its built-in defaults for these, so the UI
    /// should tell the user to set them in the installer — the other methods carry the full config.
    pub omitted_config_keys: Vec<String>,
    /// From the server: the MSI's path on this server, for the browser to download. `None`
    /// downloads it from the internet through `/api/install/windows-msi`.
    pub download_path: Option<String>,
}

/// Everything the UI needs to install (or reconfigure) a daemon, one field per install method so
/// each is a first-class peer with its own content — no method is a special case bolted onto a
/// list. The binary methods are ready-to-paste commands (any api key is the [`API_KEY_PLACEHOLDER`],
/// filled in client-side); docker and msi carry their own structured content.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct InstallArtifacts {
    /// Download for Linux.
    pub linux: String,
    /// Download for macOS.
    pub macos: String,
    /// Download for Windows.
    pub windows: String,
    /// Download for FreeBSD.
    pub freebsd: String,
    /// Container image reference.
    pub docker: DockerInstall,
    /// Windows installer package.
    pub msi: MsiInstall,
    /// For a host with no outbound access: the download that fills the folder to copy to it. The
    /// commands above then install from that folder.
    pub copied_folder: Option<CopiedFolderDownload>,
    /// The binary commands with the CLI from npm in place of its install script. Only for an install
    /// from the internet.
    pub npm: Option<ShellCommands>,
}

impl InstallArtifacts {
    /// The ready-to-run command for one install method: the OS's binary command, or the Docker
    /// install command when `docker` is set. Docker is Linux-only and runs no CLI, and a reconfigure
    /// has no compose, so those combinations have no command.
    pub fn command(&self, os: DaemonOs, docker: bool, cli: CliSource) -> Option<&str> {
        if cli == CliSource::Npm {
            let npm = self.npm.as_ref().filter(|_| !docker)?;
            return Some(npm.for_os(os));
        }
        match (os, docker) {
            (DaemonOs::Linux, true) => self.docker.command.as_deref(),
            (_, true) => None,
            (DaemonOs::Linux, false) => Some(&self.linux),
            (DaemonOs::MacOS, false) => Some(&self.macos),
            (DaemonOs::Windows, false) => Some(&self.windows),
            (DaemonOs::FreeBsd, false) => Some(&self.freebsd),
        }
    }
}

/// What the caller wants the command to do — the one axis that actually varies.
///
/// `install` brings a new daemon up: it carries the api-key placeholder, fetches the binary, and
/// spells out the connectivity + advanced config, and nothing else. `rekey` is the same command
/// for a daemon that already exists on a host (a legacy daemon getting its first bound key), so
/// once that daemon has connected it also names the install to act on. `reconfigure` adjusts an
/// already-installed daemon in place: no key, no fetch, just the server-held connectivity —
/// `scanopy-daemon install` layers it over the existing `config.json`.
///
/// `install` and `rekey` are separate because the record can't tell them apart: a daemon created
/// in the wizard has `last_seen` set as soon as it connects, and the wizard refetches its command
/// after that, which must not change shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum InstallCommandType {
    Install,
    Rekey,
    Reconfigure,
}

impl InstallCommandType {
    /// Whether the emitted command carries the daemon's api key.
    ///
    /// The plaintext is never known here — the builder emits the [`API_KEY_PLACEHOLDER`] and the
    /// frontend fills it from the key it minted.
    pub fn embeds_key(&self) -> bool {
        matches!(self, Self::Install | Self::Rekey)
    }
}

/// Stand-in for the daemon's api key in an emitted command. The builder never mints, so it
/// cannot know the plaintext; it emits this token and the frontend substitutes the key it holds
/// from the provision/associate response. Keeps command *format* server-authored while the one
/// secret is handled exactly once, at mint time.
pub const API_KEY_PLACEHOLDER: &str = "<API_KEY>";

/// Resolve the daemon config to emit for a given purpose, with every server-controlled field
/// taken from the daemon record.
///
/// The advanced fields (`log_level`, `interfaces`, …) are the only ones a client can set —
/// the rest are `#[serde(skip)]` on [`DaemonArgs`] and so never survive deserialization — but
/// the overwrite is unconditional rather than trusting that, since this is what guarantees the
/// emitted artifacts describe the daemon that was actually provisioned.
fn install_args(
    public_url: &str,
    daemon: &Daemon,
    install_config: Option<&DaemonArgs>,
    command_type: InstallCommandType,
) -> DaemonArgs {
    // Only an install or re-key seeds from the caller's advanced settings; a reconfigure keeps
    // whatever is already in the daemon's config.json.
    let mut args = match command_type {
        InstallCommandType::Install | InstallCommandType::Rekey => {
            install_config.cloned().unwrap_or_default()
        }
        InstallCommandType::Reconfigure => DaemonArgs::default(),
    };

    // Both types carry the server-held connectivity. Only DaemonPoll dials the server, so only
    // it gets a server url; its absence is also how the daemon infers ServerPoll, which is why
    // no command needs `--mode`. ServerPoll instead needs the port to listen on: the one the server
    // dials, unless a reverse proxy answers there. `url` is empty for DaemonPoll.
    args.server_url = match daemon.base.mode {
        DaemonMode::DaemonPoll if !public_url.is_empty() => Some(public_url.to_string()),
        _ => None,
    };
    args.daemon_port = (daemon.base.mode == DaemonMode::ServerPoll)
        .then(|| {
            daemon.base.listen_port.or_else(|| {
                url::Url::parse(&daemon.base.url)
                    .ok()
                    .and_then(|u| u.port_or_known_default())
            })
        })
        .flatten();

    if command_type.embeds_key() {
        // name/mode only reach the MSI pre-fill (both have no CLI flag), so the command still
        // omits `--name`; the MSI needs them up front. The builder never mints, so the key flag
        // carries the placeholder and the frontend fills it in.
        args.name = Some(daemon.base.name.clone());
        args.mode = Some(daemon.base.mode);
        args.daemon_api_key = Some(API_KEY_PLACEHOLDER.to_string());
    }
    // Reconfigure carries no credential (it is displayed persistently, and omitting it leaves
    // the daemon's existing key in place) and no name/mode.

    // Which daemon on the target host the command acts on. A host can run several, and the
    // command carries no identity, so the installer would otherwise have to ask. The daemon id is
    // the right selector: non-secret, immutable, and cached in each install's config.json from the
    // handshake — so it resolves exactly, unlike a name the operator can change in the UI. It is
    // not an identity *assertion*: the server takes a provisioned daemon's identity from the 1:1
    // key binding and ignores what the client claims.
    //
    // Emitted on every reconfigure, and on a re-key of a daemon that has connected before. Never on
    // an install: a first install has nothing to select, and its command must read the same
    // before and after the daemon's first handshake.
    args.instance = match command_type {
        InstallCommandType::Install => None,
        InstallCommandType::Rekey => daemon.base.last_seen.map(|_| daemon.id.to_string()),
        InstallCommandType::Reconfigure => Some(daemon.id.to_string()),
    };

    args
}

/// Filesystem limit the encoded name has to live within.
const MAX_MSI_FILENAME_LEN: usize = 255;
const MSI_FILENAME_PREFIX: &str = "scanopy-daemon-";
const MSI_FILENAME_SUFFIX: &str = ".msi";

/// Percent-escape only what the query grammar actually needs — the `%` escape marker and the
/// `&`/`=` delimiters — plus non-ASCII, which the JScript decoder handles byte-wise. Everything
/// else survives verbatim: the whole query is base64url'd into the filename anyway, so escaping
/// spaces and backslashes bought nothing and cost 3 characters each against a tight budget.
fn escape_msi_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '%' => out.push_str("%25"),
            '&' => out.push_str("%26"),
            '=' => out.push_str("%3D"),
            c if c.is_ascii() => out.push(c),
            c => {
                let mut buf = [0u8; 4];
                for byte in c.encode_utf8(&mut buf).as_bytes() {
                    out.push_str(&format!("%{byte:02X}"));
                }
            }
        }
    }
    out
}

/// Longest query that still fits, given base64 expands 3 bytes to 4 characters.
fn max_msi_query_len() -> usize {
    let budget = MAX_MSI_FILENAME_LEN - MSI_FILENAME_PREFIX.len() - MSI_FILENAME_SUFFIX.len();
    budget / 4 * 3
}

/// Build the config query string the MSI filename encodes. Keys match the property map in
/// `backend/wix/parse-filename.js`. The api key is deliberately absent — a live credential must
/// never sit in a filename.
///
/// The whole config has to fit in a filename, which a pathological config (long url + long log
/// path + several long Windows interface names) can exceed. Pairs are taken in order until the
/// budget runs out, and [`DaemonArgs::install_config_pairs`] yields identity first, so what
/// survives is always the part that makes the installer usable. Anything dropped is returned so
/// the caller can tell the user, rather than the MSI quietly installing a differently-configured
/// daemon than the command on screen.
fn msi_config_query(args: &DaemonArgs) -> (String, Vec<String>) {
    let budget = max_msi_query_len();
    let mut query = String::new();
    let mut omitted = Vec::new();

    for pair in args.install_config_pairs() {
        let Some(key) = pair.msi_key else { continue };
        let encoded = format!("{key}={}", escape_msi_value(&pair.value));
        let separator = usize::from(!query.is_empty());
        if query.len() + separator + encoded.len() > budget {
            omitted.push(key.to_string());
            continue;
        }
        if separator == 1 {
            query.push('&');
        }
        query.push_str(&encoded);
    }

    (query, omitted)
}

/// Build the MSI download filename: the whole config query string as ONE base64url segment,
/// so the name stays short even as more config fields are added (vs one `~~field=hex~~` per
/// field, which would blow past the ~255-char filename limit). Decoded by parse-filename.js.
/// Also returns the config keys that did not fit (see [`msi_config_query`]).
pub fn encode_msi_filename(
    public_url: &str,
    daemon: &Daemon,
    install_config: Option<&DaemonArgs>,
) -> (String, Vec<String>) {
    // The MSI only ever performs a first install, so it always pre-fills the full config.
    let args = install_args(
        public_url,
        daemon,
        install_config,
        InstallCommandType::Install,
    );
    let (query, omitted) = msi_config_query(&args);
    let blob = Base64UrlUnpadded::encode_string(query.as_bytes());
    (
        format!("{MSI_FILENAME_PREFIX}{blob}{MSI_FILENAME_SUFFIX}"),
        omitted,
    )
}

/// Quote a value for the shell a user of this machine pastes a command into.
pub(crate) fn quote_for_shell(value: &str) -> String {
    if cfg!(windows) {
        quote_powershell(value)
    } else {
        quote_posix(value)
    }
}

/// Quote a value for a POSIX shell, leaving already-safe values bare so the common command
/// stays readable. Values like a Windows log path or an interface name can contain spaces.
fn quote_posix(value: &str) -> String {
    if is_shell_safe(value) {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Quote a value for PowerShell. Same intent as [`quote_posix`], but a literal single quote is
/// escaped by doubling rather than by the POSIX close-escape-reopen dance. PowerShell drops a bare
/// `--` before a script such as the ones npm installs, and passes a quoted one on.
fn quote_powershell(value: &str) -> String {
    if value != "--" && is_shell_safe(value) {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "''"))
}

fn is_shell_safe(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:,=@+".contains(c))
}

/// The `install` flags for a resolved config. DaemonPoll dials the server (so it carries
/// `--server-url`), ServerPoll is dialed by the server (so it does not). Name and site never
/// reach the CLI — the daemon learns its name via the handshake — so the command carries
/// neither; everything else set on `args` is emitted, including the `--instance` selector that
/// tells a multi-daemon host which install the command is for.
fn install_flags(args: &DaemonArgs, quote: fn(&str) -> String) -> String {
    args.install_config_pairs()
        .iter()
        .filter_map(|p| {
            p.cli_flag.map(|flag| {
                // The key value is left bare: an api key is always shell-safe, and the
                // placeholder must stay a clean find-and-replace target for the frontend —
                // quoting `<API_KEY>` would leave stray quotes around the substituted key.
                let value = if flag == "--daemon-api-key" {
                    p.value.clone()
                } else {
                    quote(&p.value)
                };
                format!("{flag} {value}")
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Quote a compose env value if YAML would otherwise mis-read it. Values sit in a
/// `- KEY=value` list item, where most characters are fine bare; leading/trailing whitespace
/// and a ` #` (which starts a comment) are the cases that need quoting.
fn quote_yaml(value: &str) -> String {
    let needs_quoting = value.trim() != value || value.contains(" #") || value.contains('"');
    if !needs_quoting {
        return value.to_string();
    }
    format!("\"{}\"", value.replace('\\', r"\\").replace('"', "\\\""))
}

/// The `SCANOPY_*` environment variables the docker daemon is configured with, as `KEY=value`
/// lines. This is the daemon's config expressed for compose.
///
/// The set comes from the same [`DaemonArgs::install_config_pairs`] table as the CLI and MSI
/// artifacts, so they cannot drift. Notably no site id, user id, name or mode: those are
/// `#[serde(skip)]` on [`DaemonArgs`] precisely because a client must not assert them, and the
/// binary install command dropped them for the same reason — identity comes from the 1:1
/// api-key binding and the handshake. A compose that asserted them could disagree with the
/// record its key is bound to.
///
/// For a reconfigure these are exactly the vars that changed (connectivity), so the UI can show
/// them as a swap-in for the operator's existing compose rather than a whole replacement file.
fn docker_env_lines(args: &DaemonArgs, seed_credential_refs: &[IntegrationTarget]) -> Vec<String> {
    let mut env: Vec<String> = args
        .install_config_pairs()
        .iter()
        .filter_map(|p| {
            p.env_var
                .map(|key| format!("{key}={}", quote_yaml(&p.value)))
        })
        .collect();

    if !seed_credential_refs.is_empty() {
        let tokens = seed_credential_refs
            .iter()
            .map(|t| t.to_string())
            .collect::<Vec<_>>()
            .join(",");
        env.push(format!("SCANOPY_CREDENTIAL_IDS={}", quote_yaml(&tokens)));
    }

    env
}

/// The Docker install as one paste: write `compose` into a `scanopy-daemon` folder and start it,
/// after `load` when the image comes from the server or a copied folder. Run again, it rewrites the file and
/// recreates the container.
fn docker_install_command(compose: &str, load: Option<&str>) -> String {
    let load = load.map(|load| format!("{load}\n")).unwrap_or_default();
    crate::server::license::install_artifacts::in_bash(&format!(
        "# Make a folder for the daemon's compose file\nmkdir -p {DOCKER_INSTALL_DIR} && cd {DOCKER_INSTALL_DIR}\n{load}# Write the compose file\ncat > docker-compose.yml <<'{COMPOSE_END}'\n{compose}\n{COMPOSE_END}\n# Start the daemon\ndocker compose up -d"
    ))
}

/// Build the full `docker-compose.yml` for a first install, from the config env lines.
fn docker_compose(env_lines: &[String], daemon: &Daemon, source: &DaemonDownload) -> String {
    let mut env = env_lines.to_vec();

    // Docker-only: logs must land on the mounted volume to survive the container, so a log file
    // is always set even when the CLI install would leave the platform default in place.
    if !env.iter().any(|e| e.starts_with("SCANOPY_LOG_FILE=")) {
        env.push(format!(
            "SCANOPY_LOG_FILE=/var/log/scanopy/{}.log",
            daemon.base.name
        ));
    }

    let volumes = [
        format!("daemon-config:{DOCKER_CONFIG_DIR}"),
        "/var/run/docker.sock:/var/run/docker.sock:ro".to_string(),
        "/var/log/scanopy:/var/log/scanopy".to_string(),
    ];

    let mut lines = vec!["services:".to_string(), "  daemon:".to_string()];
    lines.extend(
        source
            .daemon_image_lines("latest")
            .iter()
            .map(|l| format!("    {l}")),
    );
    lines.extend([
        "    container_name: scanopy-daemon".to_string(),
        "    network_mode: host".to_string(),
        "    privileged: true".to_string(),
        "    restart: unless-stopped".to_string(),
        "    environment:".to_string(),
    ]);
    lines.extend(env.iter().map(|e| format!("      - {e}")));
    lines.push("    volumes:".to_string());
    lines.extend(volumes.iter().map(|v| format!("      - {v}")));
    lines.push(String::new());
    lines.push("volumes:".to_string());
    lines.push("  daemon-config:".to_string());

    lines.join("\n")
}

/// Assemble the install artifacts for a daemon, shaped by what they are for.
///
/// This is a pure function of its inputs — it never mints or persists anything. Any api key in
/// the emitted commands is the [`API_KEY_PLACEHOLDER`], filled in client-side.
pub fn build_install_artifacts(
    public_url: &str,
    daemon: &Daemon,
    install_config: Option<&DaemonArgs>,
    seed_credential_refs: &[IntegrationTarget],
    command_type: InstallCommandType,
    source: impl Into<DaemonDownload>,
) -> InstallArtifacts {
    let source = source.into();
    let public_url = public_url.trim_end_matches('/');
    let args = install_args(public_url, daemon, install_config, command_type);
    // A daemon that accepts the server's self-signed certificate downloads from it the same way.
    let insecure = args.allow_self_signed_certs == Some(true);

    // A reconfigure runs against an already-installed daemon, so it must not re-fetch the
    // binary — it only re-asserts config. An install fetches: even re-keying a legacy daemon,
    // picking up the current binary alongside the new key is desirable.
    let (linux, macos, freebsd, windows, npm) = match command_type {
        InstallCommandType::Reconfigure => {
            let unix = format!(
                "{UNIX_DAEMON} install {}",
                install_flags(&args, quote_posix)
            );
            (
                unix.clone(),
                unix.clone(),
                unix,
                // On Windows the binary lives in Program Files rather than on PATH.
                format!(
                    "{WINDOWS_DAEMON} install {}",
                    install_flags(&args, quote_powershell)
                ),
                None,
            )
        }
        InstallCommandType::Install | InstallCommandType::Rekey => {
            let flags = install_flags(&args, quote_posix);
            let windows_flags = install_flags(&args, quote_powershell);
            let unix = |os| source.unix_install(os, &flags, insecure);
            (
                unix(DaemonOs::Linux),
                unix(DaemonOs::MacOS),
                unix(DaemonOs::FreeBsd),
                source.windows_install(&windows_flags, insecure),
                match &source {
                    DaemonDownload::Internet(internet) => {
                        Some(internet.npm_install(&flags, &windows_flags))
                    }
                    DaemonDownload::Server { .. } | DaemonDownload::Folder { .. } => None,
                },
            )
        }
    };

    // Docker's config as env lines. An *install* also gets a ready-to-run compose; a
    // *reconfigure* gets no compose — replacing a running container's whole compose would drop
    // the operator's own settings — only the changed env vars, which the UI shows as a swap-in.
    // The daemon reads its key + prior config from the persisted `daemon-config` volume either
    // way, just as the binary reconfigure relies on the on-disk config.json.
    let docker_env = docker_env_lines(&args, seed_credential_refs);
    let first_install = command_type != InstallCommandType::Reconfigure;
    let compose = first_install.then(|| docker_compose(&docker_env, daemon, &source));

    let (msi_filename, msi_omitted_config_keys) =
        encode_msi_filename(public_url, daemon, install_config);

    InstallArtifacts {
        linux,
        macos,
        freebsd,
        windows,
        docker: DockerInstall {
            command: compose.as_deref().map(|compose| {
                docker_install_command(compose, source.docker_load(insecure).as_deref())
            }),
            compose,
            env: docker_env,
        },
        msi: MsiInstall {
            filename: msi_filename,
            omitted_config_keys: msi_omitted_config_keys,
            download_path: source.msi_download_path(),
        },
        copied_folder: source.copied_folder_download(public_url, insecure),
        npm,
    }
}

/// What one upgrade step does. The UI labels each step by its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum UpgradeStepType {
    /// Fetch the new binary into place.
    Download,
    /// Restart the daemon's service onto the new binary.
    Restart,
    /// Stop the daemon's service (Windows, daemons installed before the install engine).
    Stop,
    /// Start the daemon's service (Windows, daemons installed before the install engine).
    Start,
}

/// One command of a binary upgrade, in the order it runs.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpgradeStep {
    pub r#type: UpgradeStepType,
    /// The shell command to run.
    pub command: String,
}

impl UpgradeStep {
    fn new(r#type: UpgradeStepType, command: impl Into<String>) -> Self {
        Self {
            r#type,
            command: command.into(),
        }
    }
}

/// The docker upgrade method.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DockerUpgrade {
    /// Copies the daemon's config onto the `daemon-config` volume before the recreate. Set for
    /// images that keep config outside the volume, where the recreate would otherwise erase it.
    pub config_copy: Option<String>,
    /// From the server: downloads and loads the bundle's image, before `pinned_image` is swapped
    /// in. `None` from the internet.
    pub load: Option<String>,
    /// Recreates the container: on the `latest` tag after a pull from the internet, or on the
    /// swapped-in `pinned_image` after `load` from the server.
    pub pull: String,
    /// The compose `image:` line pinned to this server's version.
    pub pinned_image: String,
}

/// Everything the UI needs to upgrade a daemon: the binary steps per OS, and the docker method.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpgradeArtifacts {
    /// Binary upgrade steps on Linux.
    pub linux: Vec<UpgradeStep>,
    /// Binary upgrade steps on macOS.
    pub macos: Vec<UpgradeStep>,
    /// Binary upgrade steps on Windows.
    pub windows: Vec<UpgradeStep>,
    /// Binary upgrade steps on FreeBSD.
    pub freebsd: Vec<UpgradeStep>,
    pub docker: DockerUpgrade,
    /// Restarts the daemon as it is installed now, without upgrading it.
    pub restart: RestartCommands,
    /// The restart step names the service after the daemon, as installs from before the install
    /// engine were named. Such a daemon may have been set up differently, so the UI points the
    /// operator to `scanopy-daemon list` for the real service.
    pub legacy_service_name: bool,
}

/// The command that restarts a daemon, per way it can be installed.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RestartCommands {
    /// For a systemd service.
    pub linux: String,
    /// For a launchd service.
    pub macos: String,
    /// For an rc.d service.
    pub freebsd: String,
    /// For a Windows service, in PowerShell.
    pub windows: String,
    /// Run in the folder that holds the compose file.
    pub docker: String,
}

/// How `daemon` restarts, by the version that installed it. The upgrade steps end with the same
/// restart, except for a daemon the `scanopy` CLI upgrades, which that upgrade restarts itself.
fn restart_commands(daemon: &Daemon, source: &DaemonDownload) -> RestartCommands {
    use crate::installer::daemon::{launchd_label, service_id};

    let version = daemon.base.version.as_ref();
    let docker = "docker compose restart daemon".to_string();
    if !installed_by_install_engine(version) {
        let name = &daemon.base.name;
        let service = quote_posix(&service_id(name));
        return RestartCommands {
            linux: format!("sudo systemctl restart {service}"),
            macos: format!(
                "sudo launchctl kickstart -k {}",
                quote_posix(&format!("system/{}", launchd_label(name)))
            ),
            freebsd: format!("sudo service {service} restart"),
            // Waits for the stop, which `sc.exe stop` followed by `sc.exe start` does not.
            windows: format!("Restart-Service {}", quote_powershell(&service_id(name))),
            docker,
        };
    }
    let has_cli = matches!(source, DaemonDownload::Internet(_)) && expects_installer_cli(version);
    let restart = format!("restart --instance {}", daemon.id);
    let (unix, windows) = if has_cli {
        (
            format!("{UNIX_CLI} daemon {restart}"),
            format!("{WINDOWS_CLI} daemon {restart}"),
        )
    } else {
        (
            format!("{UNIX_DAEMON} {restart}"),
            format!("{WINDOWS_DAEMON} {restart}"),
        )
    };
    RestartCommands {
        linux: unix.clone(),
        macos: unix.clone(),
        freebsd: unix,
        windows,
        docker,
    }
}

/// Program Files directory the Windows installer places the daemon binary in.
const WINDOWS_BIN_DIR: &str = "$env:ProgramFiles\\Scanopy";

/// Assemble the upgrade steps for a daemon.
///
/// A daemon installed by the install engine is restarted with `restart --instance <daemon id>`.
/// Online, the `scanopy` CLI downloads the binary and restarts the daemon. From a server's own
/// download, the restart runs the binary the download step just placed, so it has the subcommand
/// whatever version the daemon reports. Either way the installer resolves the id to the slot's service on its
/// own. The server never names the service. Older daemons get the service named after the
/// daemon, which is how they were registered before slots.
pub fn build_upgrade_artifacts(
    daemon: &Daemon,
    source: impl Into<DaemonDownload>,
) -> UpgradeArtifacts {
    use crate::installer::daemon::service_id;
    use UpgradeStepType::{Download, Restart, Start, Stop};

    let source = source.into();
    let version = daemon.base.version.as_ref();
    let legacy_service_name = !installed_by_install_engine(version);
    let unix_download = |os| UpgradeStep::new(Download, source.unix_upgrade_download(os));
    let restart = restart_commands(daemon, &source);
    let unix = |os, restart: &str| vec![unix_download(os), UpgradeStep::new(Restart, restart)];

    let (linux, macos, freebsd, windows) = if legacy_service_name {
        let windows_service = quote_powershell(&service_id(&daemon.base.name));
        (
            unix(DaemonOs::Linux, &restart.linux),
            unix(DaemonOs::MacOS, &restart.macos),
            unix(DaemonOs::FreeBsd, &restart.freebsd),
            // The running exe is locked, so it is stopped before being overwritten in place.
            vec![
                UpgradeStep::new(Stop, format!("sc.exe stop {windows_service}")),
                UpgradeStep::new(
                    Download,
                    source.windows_exe_download(
                        &format!("{WINDOWS_BIN_DIR}\\scanopy-daemon.exe"),
                        false,
                    ),
                ),
                UpgradeStep::new(Start, format!("sc.exe start {windows_service}")),
            ],
        )
    } else if let DaemonDownload::Internet(internet) = &source {
        // Get the current CLI, which downloads, checks and places the new binary and restarts the
        // daemon. It finds every daemon the install engine set up.
        let instance = daemon.id.to_string();
        let upgrade = |cli| internet.cli_daemon(cli, &format!("upgrade --instance {instance}"));
        let unix = |_os| {
            vec![
                UpgradeStep::new(Download, internet.unix_cli_bootstrap()),
                UpgradeStep::new(Restart, upgrade(UNIX_CLI)),
            ]
        };
        (
            unix(DaemonOs::Linux),
            unix(DaemonOs::MacOS),
            unix(DaemonOs::FreeBsd),
            vec![
                UpgradeStep::new(Download, internet.windows_cli_bootstrap()),
                UpgradeStep::new(Restart, upgrade(WINDOWS_CLI)),
            ],
        )
    } else {
        let windows = vec![
            // Windows refuses to overwrite a running exe but lets it be renamed, and every daemon
            // on the host runs the same one. Download beside it, move the running copy aside, and
            // move the new one in. The retired copy gets a unique name: an earlier one can still be
            // running (another daemon not yet restarted), and an in-use file can't be replaced.
            // `restart` and `install` clear retired copies once released. Errors stop the chain,
            // so a failed download never moves the working exe away.
            UpgradeStep::new(
                Download,
                format!(
                    "$ErrorActionPreference = 'Stop'; \
                     {}; \
                     Move-Item \"{WINDOWS_BIN_DIR}\\scanopy-daemon.exe\" \"{WINDOWS_BIN_DIR}\\scanopy-daemon.$(Get-Date -Format yyyyMMddHHmmss).old\"; \
                     Move-Item \"{WINDOWS_BIN_DIR}\\scanopy-daemon.new\" \"{WINDOWS_BIN_DIR}\\scanopy-daemon.exe\"",
                    source.windows_exe_download(
                        &format!("{WINDOWS_BIN_DIR}\\scanopy-daemon.new"),
                        false
                    )
                ),
            ),
            UpgradeStep::new(Restart, &restart.windows),
        ];
        (
            unix(DaemonOs::Linux, &restart.linux),
            unix(DaemonOs::MacOS, &restart.macos),
            unix(DaemonOs::FreeBsd, &restart.freebsd),
            windows,
        )
    };

    UpgradeArtifacts {
        linux,
        macos,
        windows,
        freebsd,
        docker: DockerUpgrade {
            // `-n` never overwrites a config already on the volume.
            config_copy: (!persists_docker_config(version)).then(|| {
                format!(
                    "docker compose exec daemon sh -c 'mkdir -p {DOCKER_CONFIG_DIR} && cp -rn /root/.config/daemon/. {DOCKER_CONFIG_DIR}/'"
                )
            }),
            load: source.docker_load(false),
            pull: match source {
                DaemonDownload::Internet(_) => "docker compose pull\ndocker compose up -d",
                DaemonDownload::Server { .. } | DaemonDownload::Folder { .. } => "docker compose up -d",
            }
            .to_string(),
            // On Scarf the swap-in moves a daemon still on `ghcr.io` onto Scarf, so it carries the
            // help comment for a pull that fails there.
            pinned_image: source
                .daemon_image_lines(&format!("v{}", own_version()))
                .join("\n"),
        },
        restart,
        legacy_service_name,
    }
}

#[cfg(test)]
mod tests;
