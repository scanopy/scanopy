//! The daemon bundle: the daemon release files a self-hosted server serves on its LAN, so a daemon
//! host with no internet access installs and upgrades from the server.
//!
//! `scanopy daemon download` and the air-gapped server download (`installer::bundle`) fetch the
//! bundle into a `daemon-bundle` folder next to the server. The folder is read from the filesystem on each
//! request, never stored. Only the names in [`DaemonBundleFile`] are ever served.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::header;
use axum::response::Response;
use semver::Version;
use serde::{Deserialize, Serialize};
use strum::{Display, EnumIter, EnumString, IntoEnumIterator};
use utoipa::ToSchema;

use super::super::base::DaemonOs;
use super::super::version::own_version;
use super::{DAEMON_IMAGE_GHCR_REPO, DownloadSource, UNIX_CLI, WINDOWS_CLI};
use crate::installer::daemon::download::DaemonDownloadArgs;
use crate::server::config::{AppState, DeploymentType, get_deployment_type};
use crate::server::shared::types::api::ApiError;

/// The bundle folder, relative to the server's working directory: `/app` in the Docker image, and
/// `/opt/scanopy` for the binary install's systemd unit.
pub const DAEMON_BUNDLE_FOLDER: &str = "daemon-bundle";
/// Holds the release tag the bundle was downloaded for. The download step writes it last, so the
/// file exists only when every other file arrived.
pub const DAEMON_BUNDLE_VERSION_FILE: &str = "version";

/// The daemon image for the release `tag`, which the bundle saves.
pub fn daemon_image(tag: &str) -> String {
    format!("{DAEMON_IMAGE_GHCR_REPO}:{tag}")
}

/// The route a daemon host downloads bundle files from.
pub const DAEMON_BUNDLE_ROUTE: &str = "/api/daemon-bundle";

/// A CPU architecture daemon files are published for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleArch {
    Amd64,
    Arm64,
}

impl BundleArch {
    /// The Docker platform suffix.
    fn slug(self) -> &'static str {
        match self {
            Self::Amd64 => "amd64",
            Self::Arm64 => "arm64",
        }
    }

    /// What `uname -m` prints for it, other than the slug: Linux and macOS print x86_64 for amd64,
    /// and Linux prints aarch64 for arm64. FreeBSD prints the slug, as macOS does for arm64.
    fn uname_aliases(self) -> &'static [&'static str] {
        match self {
            Self::Amd64 => &["x86_64"],
            Self::Arm64 => &["aarch64"],
        }
    }
}

/// Every file the bundle holds. The name is exactly the file name on disk and in the URL, and
/// nothing outside this list resolves, so a request can't name any other path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, EnumString, EnumIter)]
pub enum DaemonBundleFile {
    #[strum(serialize = "scanopy-daemon-linux-amd64")]
    LinuxAmd64,
    #[strum(serialize = "scanopy-daemon-linux-arm64")]
    LinuxArm64,
    #[strum(serialize = "scanopy-daemon-darwin-amd64")]
    DarwinAmd64,
    #[strum(serialize = "scanopy-daemon-darwin-arm64")]
    DarwinArm64,
    #[strum(serialize = "scanopy-daemon-freebsd-amd64")]
    FreebsdAmd64,
    #[strum(serialize = "scanopy-daemon-windows-amd64.exe")]
    WindowsExe,
    #[strum(serialize = "scanopy-daemon-windows-amd64.msi")]
    WindowsMsi,
    /// `docker save` of the daemon image for the release, a release asset like the binaries.
    #[strum(serialize = "scanopy-daemon-image-amd64.tar")]
    ImageAmd64,
    #[strum(serialize = "scanopy-daemon-image-arm64.tar")]
    ImageArm64,
}

impl DaemonBundleFile {
    /// The architecture an image archive holds, or `None` for the other files.
    fn image_arch(self) -> Option<BundleArch> {
        match self {
            Self::ImageAmd64 => Some(BundleArch::Amd64),
            Self::ImageArm64 => Some(BundleArch::Arm64),
            _ => None,
        }
    }

    /// The OS and architecture a Unix binary runs on, or `None` for the other files.
    fn unix_binary(self) -> Option<(DaemonOs, BundleArch)> {
        match self {
            Self::LinuxAmd64 => Some((DaemonOs::Linux, BundleArch::Amd64)),
            Self::LinuxArm64 => Some((DaemonOs::Linux, BundleArch::Arm64)),
            Self::DarwinAmd64 => Some((DaemonOs::MacOS, BundleArch::Amd64)),
            Self::DarwinArm64 => Some((DaemonOs::MacOS, BundleArch::Arm64)),
            Self::FreebsdAmd64 => Some((DaemonOs::FreeBsd, BundleArch::Amd64)),
            _ => None,
        }
    }
}

impl DaemonBundleFile {
    /// The architecture the file is built for, or `None` for the Windows files, which have one.
    fn arch(self) -> Option<BundleArch> {
        self.image_arch()
            .or_else(|| self.unix_binary().map(|(_, arch)| arch))
    }

    /// The file a request names: its own name, or that name with the architecture spelled as
    /// `uname -m` prints it, so a command can name `scanopy-daemon-linux-$(uname -m)` with no
    /// mapping of its own. An architecture with no file resolves to nothing, so the download 404s
    /// and stops the command.
    pub fn from_request_name(name: &str) -> Option<Self> {
        Self::iter().find(|file| {
            let canonical = file.to_string();
            canonical == name
                || file.arch().is_some_and(|arch| {
                    arch.uname_aliases().iter().any(|alias| {
                        canonical.replacen(&format!("-{}", arch.slug()), &format!("-{alias}"), 1)
                            == name
                    })
                })
        })
    }

    /// The name with `$(uname -m)` in place of the architecture, for the host's shell to expand.
    fn for_host_arch(self) -> String {
        match self.arch() {
            Some(arch) => {
                self.to_string()
                    .replacen(&format!("-{}", arch.slug()), "-$(uname -m)", 1)
            }
            None => self.to_string(),
        }
    }
}

/// The Unix binary for `os`, named for the host's architecture.
pub(super) fn unix_binary_for_host(os: DaemonOs) -> String {
    DaemonBundleFile::iter()
        .find(|file| file.unix_binary().is_some_and(|(file_os, _)| file_os == os))
        .map(DaemonBundleFile::for_host_arch)
        .expect("every Unix OS has a daemon binary")
}

/// The daemon image archive, named for the host's architecture.
pub(super) fn image_for_host() -> String {
    DaemonBundleFile::ImageAmd64.for_host_arch()
}

/// Where daemon commands download from: the internet, or this server's bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonDownload {
    Internet(DownloadSource),
    /// The server's bundle, at its public URL (no trailing slash), holding `version`.
    Server {
        url: String,
        version: Version,
    },
    /// A `daemon-bundle` folder for `version`, downloaded on a machine with internet access and
    /// copied to the daemon's host, for a host with no outbound access at all.
    Folder {
        version: Version,
        /// Where the download machine gets the `scanopy` CLI that downloads the bundle.
        source: DownloadSource,
    },
}

impl DaemonDownload {
    /// The source for a request. `offline` asks for the server's bundle, which Cloud never has and
    /// a self-hosted server has only once the download step's folder is in place.
    pub async fn for_request(
        state: &AppState,
        offline: bool,
        copied_folder: bool,
    ) -> Result<Self, ApiError> {
        if copied_folder {
            if offline {
                return Err(ApiError::bad_request(
                    "Pick one place the daemon files come from: this server or a copied folder.",
                ));
            }
            return Ok(Self::Folder {
                version: own_version(),
                source: DownloadSource::for_server(state).await,
            });
        }
        if !offline {
            return Ok(Self::Internet(DownloadSource::for_server(state).await));
        }
        if get_deployment_type(&state.config) == DeploymentType::Cloud {
            return Err(ApiError::bad_request(
                "Scanopy Cloud has no daemon bundle. Install with the commands that download from the internet.",
            ));
        }
        match DaemonBundleContents::read(&daemon_bundle_dir()).await {
            DaemonBundleContents::Present { version } => Ok(Self::Server {
                url: state.config.public_url.trim_end_matches('/').to_string(),
                version,
            }),
            DaemonBundleContents::Absent => Err(ApiError::bad_request(
                "This server has no daemon bundle. Run the daemon bundle download and copy the daemon-bundle folder to the server.",
            )),
        }
    }

    /// The URL of one bundle file on the server. The name can hold `$(uname -m)` for the host's
    /// shell to expand.
    pub(super) fn file_url(url: &str, file: &str) -> String {
        format!("{url}{DAEMON_BUNDLE_ROUTE}/{file}")
    }
}

/// The bundle folder this server reads.
pub fn daemon_bundle_dir() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_default()
        .join(DAEMON_BUNDLE_FOLDER)
}

static BUNDLE_REFUSED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Serve no bundle from `dir` until the server restarts. Called when it can't be limited to
/// administrators.
pub fn refuse_daemon_bundle(dir: PathBuf) {
    let _ = BUNDLE_REFUSED.set(dir);
}

fn bundle_refused(dir: &Path) -> bool {
    BUNDLE_REFUSED.get().is_some_and(|refused| refused == dir)
}

/// What the server's bundle folder holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DaemonBundleContents {
    /// No `version` file: the download step never ran, or its folder wasn't copied to the server.
    #[schema(title = "Absent")]
    Absent,
    /// Every file, downloaded for `version`.
    #[schema(title = "Present")]
    Present {
        /// The release the download step wrote to the bundle's `version` file. Offline Docker
        /// commands name the image by it, since that is the image the archive loads.
        #[schema(value_type = String)]
        version: Version,
    },
}

/// The server's daemon bundle, and how to add one.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DaemonBundleStatus {
    /// The folder the server reads the bundle from.
    pub path: String,
    /// This server's version. Daemons should run the same one.
    #[schema(value_type = String)]
    pub server_version: Version,
    /// Run on a machine with internet access: downloads the bundle for `server_version` into a
    /// `daemon-bundle` folder, to copy to `path`.
    pub download_command: String,
    pub contents: DaemonBundleContents,
}

impl DaemonBundleStatus {
    /// Reads the bundle folder at `dir`. `source` is where the download machine gets the CLI.
    pub async fn read(dir: &Path, source: DownloadSource) -> Self {
        let server_version = own_version();
        let args = DaemonDownloadArgs {
            tag: format!("v{server_version}"),
            server_url: None,
            daemon_api_key: None,
            allow_self_signed_certs: false,
            release_dir: None,
        };
        let (unix, windows) = daemon_download_commands(source, &args);
        Self {
            path: dir.display().to_string(),
            // A Windows server's bundle is downloaded on a Windows machine, in PowerShell.
            download_command: if cfg!(windows) { windows } else { unix },
            server_version,
            contents: DaemonBundleContents::read(dir).await,
        }
    }
}

impl DaemonBundleContents {
    /// Whether the folder at `dir` holds a complete bundle, from its version file.
    pub async fn read(dir: &Path) -> Self {
        if bundle_refused(dir) {
            return Self::Absent;
        }
        let version = tokio::fs::read_to_string(dir.join(DAEMON_BUNDLE_VERSION_FILE))
            .await
            .ok()
            .and_then(|tag| Version::parse(tag.trim().trim_start_matches('v')).ok());
        match version {
            Some(version) => Self::Present { version },
            None => Self::Absent,
        }
    }
}

/// `scanopy daemon download` with `args`, after the CLI's bootstrap from `source`: Bash for Linux
/// and macOS, then PowerShell for Windows.
pub(crate) fn daemon_download_commands(
    source: DownloadSource,
    args: &DaemonDownloadArgs,
) -> (String, String) {
    (
        format!(
            "{} && {UNIX_CLI} daemon download {}",
            source.unix_cli_bootstrap(),
            args.render_flags(super::quote_posix)
        ),
        format!(
            "{}; {WINDOWS_CLI} daemon download {}",
            source.windows_cli_bootstrap(),
            args.render_flags(super::quote_powershell)
        ),
    )
}

/// Streams one bundle file from `dir`. Only a [`DaemonBundleFile`] name resolves.
pub async fn serve_bundle_file(dir: &Path, name: &str) -> Result<Response, ApiError> {
    let file = DaemonBundleFile::from_request_name(name)
        .ok_or_else(|| ApiError::not_found(format!("{name} is not a daemon bundle file")))?;
    let missing = || {
        ApiError::not_found(format!(
            "This server has no {file}. Run the daemon bundle download again and copy the daemon-bundle folder to {}.",
            dir.display()
        ))
    };
    if bundle_refused(dir) {
        // Goes to other hosts, so the reason stays on this one. The service writes no log where the
        // log itself is the problem, and an upgrade starts with the same check.
        return Err(ApiError::not_found(
            "This server isn't giving out its daemon-bundle files. The reason is in its log. If it isn't there, an administrator can open the server in Scanopy and run its upgrade command, which shows it, or upgrades the server if nothing is wrong."
                .to_string(),
        ));
    }
    let handle = tokio::fs::File::open(dir.join(file.to_string()))
        .await
        .map_err(|_| missing())?;
    let metadata = handle.metadata().await.map_err(|_| missing())?;
    if !metadata.is_file() {
        return Err(missing());
    }
    Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, metadata.len())
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{file}\""),
        )
        .body(Body::from_stream(tokio_util::io::ReaderStream::new(handle)))
        .map_err(|e| ApiError::internal_error(&e.to_string()))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The flags an emitted `scanopy daemon download` command runs with, after the CLI's bootstrap.
    /// Values are single-quoted only when they hold a character the shell reads.
    pub(in super::super) fn download_args(command: &str) -> DaemonDownloadArgs {
        use clap::Parser;
        #[derive(Parser)]
        struct Cli {
            #[command(flatten)]
            args: DaemonDownloadArgs,
        }
        let (_, flags) = command
            .split_once(" daemon download ")
            .expect("the command runs scanopy daemon download");
        let words = flags.split_whitespace().map(|w| w.trim_matches('\''));
        Cli::try_parse_from(std::iter::once("scanopy").chain(words))
            .expect("the emitted flags parse")
            .args
    }

    /// The daemon assets the release workflow publishes: each build-matrix `binary:` entry and the
    /// MSI's artifact `name:` and each saved image's `daemon_archive:`.
    fn released_daemon_assets() -> BTreeSet<String> {
        let workflow = include_str!("../../../../../../.github/workflows/release.yml");
        workflow
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                line.strip_prefix("binary: ")
                    .or_else(|| line.strip_prefix("name: "))
                    .or_else(|| line.strip_prefix("daemon_archive: "))
            })
            .map(str::trim)
            .filter(|name| name.starts_with("scanopy-daemon-"))
            .map(str::to_string)
            .collect()
    }

    /// A daemon asset added to or dropped from the release changes what the bundle must hold.
    #[test]
    fn the_bundle_holds_every_released_daemon_asset() {
        let bundled: BTreeSet<String> = DaemonBundleFile::iter()
            .map(|file| file.to_string())
            .collect();
        assert_eq!(bundled, released_daemon_assets());
    }

    #[tokio::test]
    async fn a_bundle_is_present_only_with_its_version_file() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("nothing-here");
        assert_eq!(
            DaemonBundleStatus::read(&missing, DownloadSource::Scarf)
                .await
                .contents,
            DaemonBundleContents::Absent
        );

        std::fs::write(dir.path().join("scanopy-daemon-linux-amd64"), b"daemon").unwrap();
        assert_eq!(
            DaemonBundleStatus::read(dir.path(), DownloadSource::Scarf)
                .await
                .contents,
            DaemonBundleContents::Absent
        );

        std::fs::write(dir.path().join(DAEMON_BUNDLE_VERSION_FILE), "v0.18.2\n").unwrap();
        let status = DaemonBundleStatus::read(dir.path(), DownloadSource::Scarf).await;
        assert_eq!(
            status.contents,
            DaemonBundleContents::Present {
                version: Version::new(0, 18, 2)
            }
        );
        assert_eq!(status.server_version, own_version());
        // The download fetches this server's release, and reports on no daemon.
        let args = download_args(&status.download_command);
        assert_eq!(args.tag, format!("v{}", own_version()));
        assert_eq!(args.daemon_api_key, None);
    }

    #[tokio::test]
    async fn a_known_file_streams_whole() {
        let dir = tempfile::tempdir().unwrap();
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(dir.path().join("scanopy-daemon-windows-amd64.exe"), &bytes).unwrap();

        let response = serve_bundle_file(dir.path(), "scanopy-daemon-windows-amd64.exe")
            .await
            .unwrap();
        assert_eq!(
            response.headers()[header::CONTENT_LENGTH],
            bytes.len().to_string().as_str()
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(body.as_ref(), bytes.as_slice());
    }

    #[tokio::test]
    async fn a_refused_bundle_is_neither_listed_nor_served() {
        let dir = tempfile::tempdir().unwrap();
        let name = "scanopy-daemon-windows-amd64.exe";
        std::fs::write(dir.path().join(DAEMON_BUNDLE_VERSION_FILE), "0.18.2").unwrap();
        std::fs::write(dir.path().join(name), "daemon").unwrap();
        assert_ne!(
            DaemonBundleContents::read(dir.path()).await,
            DaemonBundleContents::Absent
        );
        assert!(serve_bundle_file(dir.path(), name).await.is_ok());

        refuse_daemon_bundle(dir.path().to_path_buf());
        assert_eq!(
            DaemonBundleContents::read(dir.path()).await,
            DaemonBundleContents::Absent
        );
        // The answer goes to other hosts, and downloading the bundle again wouldn't help.
        let refused = serve_bundle_file(dir.path(), name).await.unwrap_err();
        assert_eq!(refused.status, axum::http::StatusCode::NOT_FOUND);
        let folder = dir.path().to_string_lossy();
        assert!(!refused.message.contains(&*folder), "{}", refused.message);
    }

    #[tokio::test]
    async fn only_bundle_file_names_resolve() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("daemon-bundle");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(root.path().join("secret"), b"secret").unwrap();
        std::fs::write(dir.join("notes.txt"), b"notes").unwrap();
        std::fs::write(dir.join(DAEMON_BUNDLE_VERSION_FILE), "v0.18.2").unwrap();

        for name in [
            "../secret",
            "..%2Fsecret",
            "notes.txt",
            "version",
            "scanopy-daemon-linux-amd64/../../secret",
            "/etc/passwd",
            "",
            // Architectures and OS pairs the release doesn't build.
            "scanopy-daemon-linux-armv7l",
            "scanopy-daemon-freebsd-aarch64",
            "scanopy-daemon-windows-x86_64.exe",
        ] {
            let error = serve_bundle_file(&dir, name).await.unwrap_err();
            assert_eq!(error.status, axum::http::StatusCode::NOT_FOUND, "{name}");
        }
    }

    /// A command names the architecture as `uname -m` prints it, and gets the file built for it.
    #[tokio::test]
    async fn an_architecture_spelled_as_uname_prints_it_serves_its_file() {
        let dir = tempfile::tempdir().unwrap();
        for file in DaemonBundleFile::iter() {
            std::fs::write(dir.path().join(file.to_string()), file.to_string()).unwrap();
        }
        for (requested, served) in [
            ("scanopy-daemon-linux-x86_64", DaemonBundleFile::LinuxAmd64),
            ("scanopy-daemon-linux-aarch64", DaemonBundleFile::LinuxArm64),
            (
                "scanopy-daemon-darwin-x86_64",
                DaemonBundleFile::DarwinAmd64,
            ),
            ("scanopy-daemon-darwin-arm64", DaemonBundleFile::DarwinArm64),
            (
                "scanopy-daemon-freebsd-amd64",
                DaemonBundleFile::FreebsdAmd64,
            ),
            (
                "scanopy-daemon-image-x86_64.tar",
                DaemonBundleFile::ImageAmd64,
            ),
            (
                "scanopy-daemon-image-aarch64.tar",
                DaemonBundleFile::ImageArm64,
            ),
        ] {
            let response = serve_bundle_file(dir.path(), requested).await.unwrap();
            assert!(
                response.headers()[header::CONTENT_DISPOSITION]
                    .to_str()
                    .unwrap()
                    .contains(&format!("\"{served}\"")),
                "{requested}"
            );
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            assert_eq!(body.as_ref(), served.to_string().as_bytes(), "{requested}");
        }
    }

    #[tokio::test]
    async fn a_missing_file_is_a_not_found_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let error = serve_bundle_file(dir.path(), "scanopy-daemon-image-arm64.tar")
            .await
            .unwrap_err();
        assert_eq!(error.status, axum::http::StatusCode::NOT_FOUND);
        assert!(error.message.contains("scanopy-daemon-image-arm64.tar"));
    }
}

/// Shell that sets `ARCH` to the host's architecture as the bundle's file names spell it, for a
/// command that reads the bundle from a folder rather than through the server, which resolves
/// `uname -m` spellings itself.
pub(super) fn folder_arch_shell() -> String {
    let arms: String = [BundleArch::Amd64, BundleArch::Arm64]
        .into_iter()
        .flat_map(|arch| {
            arch.uname_aliases()
                .iter()
                .map(move |alias| format!(" {alias}) ARCH={};;", arch.slug()))
        })
        .collect();
    format!("ARCH=$(uname -m); case \"$ARCH\" in{arms} esac")
}

/// The name of `file` with `$ARCH` in place of its architecture, for after [`folder_arch_shell`].
fn for_folder_arch(file: DaemonBundleFile) -> String {
    match file.arch() {
        Some(arch) => file
            .to_string()
            .replacen(&format!("-{}", arch.slug()), "-$ARCH", 1),
        None => file.to_string(),
    }
}

/// The Unix binary for `os` in the copied folder, named with `$ARCH`.
pub(super) fn unix_binary_in_folder(os: DaemonOs) -> String {
    DaemonBundleFile::iter()
        .find(|file| file.unix_binary().is_some_and(|(file_os, _)| file_os == os))
        .map(for_folder_arch)
        .expect("every Unix OS has a daemon binary")
}

/// The daemon image archive in the copied folder, named with `$ARCH`.
pub(super) fn image_in_folder() -> String {
    for_folder_arch(DaemonBundleFile::ImageAmd64)
}

/// The download a copied-folder install runs first, on a machine with internet access. It fills a
/// `daemon-bundle` folder with every platform's daemon, so one folder serves any host.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CopiedFolderDownload {
    /// Bash, on Linux or macOS.
    pub unix: String,
    /// PowerShell, on Windows.
    pub windows: String,
}

impl DaemonDownload {
    /// The download for a copied folder, of this server's version. `None` for the other sources.
    /// With the daemon's key, the download reports its progress to `public_url`, so the setup
    /// wizard shows it. The key is the [`super::API_KEY_PLACEHOLDER`], filled in client-side.
    pub(super) fn copied_folder_download(
        &self,
        public_url: &str,
        allow_self_signed_certs: bool,
    ) -> Option<CopiedFolderDownload> {
        let Self::Folder { version, source } = self else {
            return None;
        };
        let args = DaemonDownloadArgs {
            tag: format!("v{version}"),
            server_url: Some(public_url.to_string()),
            daemon_api_key: Some(super::API_KEY_PLACEHOLDER.to_string()),
            allow_self_signed_certs,
            release_dir: None,
        };
        let (unix, windows) = daemon_download_commands(*source, &args);
        Some(CopiedFolderDownload { unix, windows })
    }
}
