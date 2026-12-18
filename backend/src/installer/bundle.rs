//! The daemon bundle download: every platform's daemon and the daemon's Docker images for one
//! release, in a `daemon-bundle` folder. A self-hosted server gives the folder to daemon hosts with
//! no internet access, and a daemon host with no outbound access installs from a copy of it.
//!
//! Every file is a release asset, the image archives included, so the download needs no Docker.
//! `scanopy server download` and `scanopy daemon download` both run these steps.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use strum::IntoEnumIterator;

use crate::installer::download::ReleaseSource;
use crate::installer::report::{InstallFailure, InstallStage};
use crate::installer::runner::{InstallContext, InstallStep, StepError, StepResultExt};
use crate::server::daemons::r#impl::install_artifacts::{
    DAEMON_BUNDLE_FOLDER, DAEMON_BUNDLE_VERSION_FILE, DaemonBundleFile,
};

/// What a download that fills the bundle reads from its settings.
pub trait BundleSettings: Send {
    /// Where the release files come from.
    fn bundle_source(&self) -> &ReleaseSource;
    /// The release the bundle is for (`v0.20.5`).
    fn bundle_tag(&self) -> &str;
    /// The folder the `daemon-bundle` folder goes in.
    fn bundle_parent(&self) -> &Path;
}

/// Fills `daemon-bundle` with every bundle file for the release, each checked against the
/// release's checksums.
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
    for file in DaemonBundleFile::iter() {
        let name = file.to_string();
        println!("    {name}");
        source.fetch(&name, &dir).await?;
    }
    std::fs::write(&version, format!("{tag}\n")).or_fail(InstallFailure::WriteFailed)?;
    Ok(dir)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// A folder holding every file of the bundle and their checksums, as a release does.
    pub(crate) fn release_dir(corrupt: Option<DaemonBundleFile>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let mut sums = String::new();
        for file in DaemonBundleFile::iter() {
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

    #[tokio::test]
    async fn every_bundle_file_lands_and_the_version_is_written_last() {
        let release = release_dir(None);
        let out = tempfile::tempdir().unwrap();
        let dir = download_bundle(
            &ReleaseSource::Dir(release.path().to_path_buf()),
            "v0.20.5",
            out.path(),
        )
        .await
        .unwrap();
        for file in DaemonBundleFile::iter() {
            let name = file.to_string();
            assert_eq!(
                std::fs::read(dir.join(&name)).unwrap(),
                name.as_bytes(),
                "{name} wasn't copied from the release"
            );
        }
        assert_eq!(
            std::fs::read_to_string(dir.join(DAEMON_BUNDLE_VERSION_FILE))
                .unwrap()
                .trim(),
            "v0.20.5"
        );
    }

    /// A file altered on the way stops the download, and the folder holds no `version`, so a
    /// server offers none of it. An image archive is checked like a binary.
    #[tokio::test]
    async fn an_altered_file_stops_the_bundle_with_no_version() {
        for corrupt in [DaemonBundleFile::LinuxArm64, DaemonBundleFile::ImageAmd64] {
            let release = release_dir(Some(corrupt));
            let out = tempfile::tempdir().unwrap();
            let err = download_bundle(
                &ReleaseSource::Dir(release.path().to_path_buf()),
                "v0.20.5",
                out.path(),
            )
            .await
            .unwrap_err();
            assert_eq!(err.failure, InstallFailure::ChecksumMismatch, "{corrupt}");
            let bundle = out.path().join(DAEMON_BUNDLE_FOLDER);
            assert!(!bundle.join(DAEMON_BUNDLE_VERSION_FILE).exists());
            assert!(!bundle.join(corrupt.to_string()).exists());
        }
    }
}
