//! Downloads a release asset and checks it against the release's `SHA256SUMS` before anything
//! installs it.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::installer::network::{NetworkProblem, error_chain};
use crate::installer::report::InstallFailure;
use crate::installer::runner::StepError;

/// The checksum file every release publishes next to its assets.
pub const CHECKSUMS_ASSET: &str = "SHA256SUMS";

const GATEWAY_LATEST: &str = "https://get.scanopy.net/latest";
const GITHUB_LATEST: &str = "https://github.com/scanopy/scanopy/releases/latest/download";

/// Where release assets come from.
#[derive(Debug, Clone)]
pub enum ReleaseSource {
    /// The latest release online: get.scanopy.net first, then GitHub. With the gateway off, GitHub
    /// only.
    Online { gateway: bool },
    /// A folder holding the assets and `SHA256SUMS`, copied from an online machine.
    Dir(PathBuf),
}

impl ReleaseSource {
    fn bases(&self) -> Vec<&'static str> {
        match self {
            Self::Online { gateway: true } => vec![GATEWAY_LATEST, GITHUB_LATEST],
            Self::Online { gateway: false } => vec![GITHUB_LATEST],
            Self::Dir(_) => Vec::new(),
        }
    }

    /// Fetch `asset` into `dest_dir` and check it against the release's checksum. An unreachable
    /// source falls through to the next one; a checksum mismatch stops, since something altered the
    /// file on the way.
    pub async fn fetch(&self, asset: &str, dest_dir: &Path) -> Result<PathBuf, StepError> {
        let dest = dest_dir.join(asset);
        if let Self::Dir(dir) = self {
            let sums = std::fs::read_to_string(dir.join(CHECKSUMS_ASSET)).map_err(|e| {
                StepError::new(
                    InstallFailure::ChecksumMismatch,
                    format!("no {CHECKSUMS_ASSET} in {}: {e}", dir.display()),
                )
            })?;
            let bytes = std::fs::read(dir.join(asset)).map_err(|e| {
                StepError::new(
                    InstallFailure::WriteFailed,
                    format!("can't read {asset} from {}: {e}", dir.display()),
                )
            })?;
            verify(&sums, asset, &bytes)?;
            write(&dest, &bytes)?;
            return Ok(dest);
        }

        let client = crate::server::shared::outbound::client(
            crate::server::shared::outbound::OutboundConnection::InstallerDownload,
        )
        .build()
        .map_err(|e| StepError::new(InstallFailure::DownloadFailed(NetworkProblem::Connect), e))?;
        let mut last = None;
        for base in self.bases() {
            match fetch_from(&client, base, asset).await {
                Ok((sums, bytes)) => {
                    verify(&sums, asset, &bytes)?;
                    write(&dest, &bytes)?;
                    return Ok(dest);
                }
                Err(err) => {
                    println!("    {base} failed: {}", err.1);
                    last = Some(err);
                }
            }
        }
        let (problem, detail) = last.unwrap_or((NetworkProblem::Connect, "no source".into()));
        Err(StepError::new(
            InstallFailure::DownloadFailed(problem),
            detail,
        ))
    }
}

async fn fetch_from(
    client: &crate::server::shared::outbound::Client,
    base: &str,
    asset: &str,
) -> Result<(String, Vec<u8>), (NetworkProblem, String)> {
    let get = |name: &str| {
        let url = format!("{base}/{name}");
        async move {
            let response = client
                .get(&url)
                .send()
                .await
                .map_err(|e| (NetworkProblem::from_transport(&e), error_chain(&e)))?;
            let status = response.status();
            if !status.is_success() {
                return Err((
                    NetworkProblem::from_status(status),
                    format!("{url} returned {status}"),
                ));
            }
            response
                .bytes()
                .await
                .map(|b| b.to_vec())
                .map_err(|e| (NetworkProblem::from_transport(&e), error_chain(&e)))
        }
    };
    let sums = get(CHECKSUMS_ASSET).await?;
    let sums = String::from_utf8(sums).map_err(|_| {
        (
            NetworkProblem::Proxy,
            format!("{CHECKSUMS_ASSET} isn't text"),
        )
    })?;
    let bytes = get(asset).await?;
    Ok((sums, bytes))
}

/// The expected digest of `asset` in a `sha256sum` file (`<hex>  <name>` or `<hex> *<name>`).
fn expected_digest<'a>(sums: &'a str, asset: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (digest, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim_start().trim_start_matches('*');
        (name == asset).then_some(digest)
    })
}

fn verify(sums: &str, asset: &str, bytes: &[u8]) -> Result<(), StepError> {
    let Some(expected) = expected_digest(sums, asset) else {
        return Err(StepError::new(
            InstallFailure::ChecksumMismatch,
            format!("{CHECKSUMS_ASSET} lists no {asset}"),
        ));
    };
    let actual = hex::encode(Sha256::digest(bytes));
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(StepError::new(
            InstallFailure::ChecksumMismatch,
            format!("{asset} has SHA-256 {actual}, the release lists {expected}"),
        ));
    }
    Ok(())
}

fn write(dest: &Path, bytes: &[u8]) -> Result<(), StepError> {
    std::fs::write(dest, bytes).map_err(|e| {
        StepError::new(
            InstallFailure::WriteFailed,
            format!("can't write {}: {e}", dest.display()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sums_for(asset: &str, bytes: &[u8]) -> String {
        format!("{}  {asset}\n", hex::encode(Sha256::digest(bytes)))
    }

    #[tokio::test]
    async fn a_bundle_file_matching_its_checksum_is_copied() {
        let bundle = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        std::fs::write(bundle.path().join("scanopy-daemon-linux-amd64"), b"binary").unwrap();
        std::fs::write(
            bundle.path().join(CHECKSUMS_ASSET),
            sums_for("scanopy-daemon-linux-amd64", b"binary"),
        )
        .unwrap();

        let path = ReleaseSource::Dir(bundle.path().to_path_buf())
            .fetch("scanopy-daemon-linux-amd64", dest.path())
            .await
            .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"binary");
    }

    #[tokio::test]
    async fn an_altered_file_fails_with_checksum_mismatch() {
        let bundle = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        std::fs::write(bundle.path().join("scanopy-daemon-linux-amd64"), b"altered").unwrap();
        std::fs::write(
            bundle.path().join(CHECKSUMS_ASSET),
            sums_for("scanopy-daemon-linux-amd64", b"binary"),
        )
        .unwrap();

        let err = ReleaseSource::Dir(bundle.path().to_path_buf())
            .fetch("scanopy-daemon-linux-amd64", dest.path())
            .await
            .unwrap_err();
        assert_eq!(err.failure, InstallFailure::ChecksumMismatch);
        assert!(!dest.path().join("scanopy-daemon-linux-amd64").exists());
    }

    #[test]
    fn the_binary_mode_marker_is_read() {
        let sums = "abc  scanopy-a\ndef *scanopy-b\n";
        assert_eq!(expected_digest(sums, "scanopy-b"), Some("def"));
        assert_eq!(expected_digest(sums, "scanopy-c"), None);
    }
}
