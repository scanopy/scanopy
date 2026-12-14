//! The daemon bundle download: every platform's daemon and the daemon's Docker images for one
//! release, in a `daemon-bundle` folder. A self-hosted server gives the folder to daemon hosts with
//! no internet access, and a daemon host with no outbound access installs from a copy of it.
//!
//! `scanopy server download` and `scanopy daemon download` both run these steps.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use async_trait::async_trait;
use strum::IntoEnumIterator;

use crate::installer::download::ReleaseSource;
use crate::installer::network::NetworkProblem;
use crate::installer::preflight::DockerState;
use crate::installer::report::{InstallFailure, InstallStage};
use crate::installer::runner::{InstallContext, InstallStep, StepError, StepResultExt};
use crate::server::daemons::r#impl::install_artifacts::{
    DAEMON_BUNDLE_FOLDER, DAEMON_BUNDLE_VERSION_FILE, DaemonBundleFile, daemon_image,
};

/// The `docker` program the bundle saves images with. Tests point it at a stub.
#[derive(Debug, Clone)]
pub struct DockerCli {
    pub program: PathBuf,
}

impl Default for DockerCli {
    fn default() -> Self {
        Self {
            program: PathBuf::from("docker"),
        }
    }
}

impl DockerCli {
    fn run(&self, args: &[&str]) -> Result<(), String> {
        let output = Command::new(&self.program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("couldn't run docker: {e}"))?;
        if output.status.success() {
            return Ok(());
        }
        Err(format!(
            "docker {} failed: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// What a download that fills the bundle reads from its settings.
pub trait BundleSettings: Send {
    fn docker(&self) -> &DockerCli;
    /// Where the release files come from.
    fn bundle_source(&self) -> &ReleaseSource;
    /// The release the bundle is for (`v0.20.5`), which names the daemon image.
    fn bundle_tag(&self) -> &str;
    /// The folder the `daemon-bundle` folder goes in.
    fn bundle_parent(&self) -> &Path;
}

/// The download saves the daemon's images, so it needs Docker and access to its socket. Checked
/// before anything is downloaded.
pub struct DockerForImages;

#[async_trait]
impl<S: BundleSettings> InstallStep<S> for DockerForImages {
    fn stage(&self) -> InstallStage {
        InstallStage::Preflight
    }
    fn describe(&self) -> &'static str {
        "Checking for Docker, which saves the daemon's images"
    }
    async fn run(&self, ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        match DockerState::probe_engine(&ctx.settings.docker().program).failure() {
            None => Ok(()),
            Some(failure) => Err(StepError::new(
                failure,
                "the download saves the daemon's Docker images, so it runs only where Docker does",
            )),
        }
    }
}

/// Fills `daemon-bundle` with every bundle file for the release, each release asset checked
/// against the release's checksums.
pub struct DownloadBundle;

#[async_trait]
impl<S: BundleSettings> InstallStep<S> for DownloadBundle {
    fn stage(&self) -> InstallStage {
        InstallStage::Download
    }
    fn describe(&self) -> &'static str {
        "Downloading the daemon for every platform"
    }
    async fn run(&self, ctx: &mut InstallContext<S>) -> Result<(), StepError> {
        let settings = &ctx.settings;
        download_bundle(
            settings.bundle_source(),
            settings.bundle_tag(),
            settings.bundle_parent(),
            settings.docker(),
        )
        .await
        .map(|_| ())
    }
}

/// Downloads the bundle for `tag` into `parent/daemon-bundle`. The `version` file is removed first
/// and written last, so a run that stops partway leaves no bundle a server would offer.
pub async fn download_bundle(
    source: &ReleaseSource,
    tag: &str,
    parent: &Path,
    docker: &DockerCli,
) -> Result<PathBuf, StepError> {
    let dir = parent.join(DAEMON_BUNDLE_FOLDER);
    std::fs::create_dir_all(&dir).or_fail(InstallFailure::WriteFailed)?;
    let version = dir.join(DAEMON_BUNDLE_VERSION_FILE);
    match std::fs::remove_file(&version) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(StepError::new(InstallFailure::WriteFailed, e));
        }
        _ => {}
    }
    let image = daemon_image(tag);
    for file in DaemonBundleFile::iter() {
        let name = file.to_string();
        match file.image_platform() {
            None => {
                println!("    {name}");
                source.fetch(&name, &dir).await?;
            }
            Some(platform) => {
                println!("    {name} ({image}, {platform})");
                let out = dir.join(&name);
                let out = out.to_string_lossy();
                docker
                    .run(&["pull", "--platform", &platform, &image])
                    .and_then(|()| {
                        docker.run(&["save", "--platform", &platform, "-o", &out, &image])
                    })
                    .map_err(|e| {
                        StepError::new(InstallFailure::DownloadFailed(NetworkProblem::Connect), e)
                    })?;
            }
        }
    }
    std::fs::write(&version, format!("{tag}\n")).or_fail(InstallFailure::WriteFailed)?;
    Ok(dir)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// A folder holding every release asset of the bundle and their checksums, as a release does.
    pub(crate) fn release_dir(corrupt: Option<DaemonBundleFile>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let mut sums = String::new();
        for file in DaemonBundleFile::iter().filter(|f| f.is_release_asset()) {
            let name = file.to_string();
            let bytes = name.as_bytes();
            let digest = hex::encode(Sha256::digest(bytes));
            sums.push_str(&format!("{digest}  {name}\n"));
            let written: &[u8] = if Some(file) == corrupt {
                b"altered"
            } else {
                bytes
            };
            std::fs::write(dir.path().join(&name), written).unwrap();
        }
        std::fs::write(dir.path().join("SHA256SUMS"), sums).unwrap();
        dir
    }

    /// A `docker` that logs its arguments and writes the file `save -o` names.
    pub(crate) fn stub_docker(dir: &Path) -> DockerCli {
        let path = dir.join("docker");
        std::fs::write(
            &path,
            format!(
                "#!/bin/bash\necho \"$*\" >> \"{}\"\nwhile [ $# -gt 0 ]; do [ \"$1\" = -o ] && : > \"$2\"; shift; done\n",
                dir.join("docker.log").display()
            ),
        )
        .unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
        DockerCli { program: path }
    }

    #[tokio::test]
    async fn every_bundle_file_lands_and_the_version_is_written_last() {
        let release = release_dir(None);
        let out = tempfile::tempdir().unwrap();
        let docker = stub_docker(out.path());
        let dir = download_bundle(
            &ReleaseSource::Dir(release.path().to_path_buf()),
            "v0.20.5",
            out.path(),
            &docker,
        )
        .await
        .unwrap();
        for file in DaemonBundleFile::iter() {
            assert!(dir.join(file.to_string()).exists(), "{file} missing");
        }
        assert_eq!(
            std::fs::read_to_string(dir.join(DAEMON_BUNDLE_VERSION_FILE))
                .unwrap()
                .trim(),
            "v0.20.5"
        );
        let log = std::fs::read_to_string(out.path().join("docker.log")).unwrap();
        assert!(log.contains(&format!(
            "pull --platform linux/arm64 {}",
            daemon_image("v0.20.5")
        )));
    }

    /// A file altered on the way stops the download, and the folder holds no `version`, so a
    /// server offers none of it.
    #[tokio::test]
    async fn an_altered_file_stops_the_bundle_with_no_version() {
        let release = release_dir(Some(DaemonBundleFile::LinuxArm64));
        let out = tempfile::tempdir().unwrap();
        let docker = stub_docker(out.path());
        let err = download_bundle(
            &ReleaseSource::Dir(release.path().to_path_buf()),
            "v0.20.5",
            out.path(),
            &docker,
        )
        .await
        .unwrap_err();
        assert_eq!(err.failure, InstallFailure::ChecksumMismatch);
        assert!(
            !out.path()
                .join(DAEMON_BUNDLE_FOLDER)
                .join(DAEMON_BUNDLE_VERSION_FILE)
                .exists()
        );
    }
}
