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
/// A tagged release's assets, under `/<tag>`.
const GITHUB_RELEASES: &str = "https://github.com/scanopy/scanopy/releases/download";

/// Where release assets come from.
#[derive(Debug, Clone)]
pub enum ReleaseSource {
    /// The latest release online: get.scanopy.net first, then GitHub. With the gateway off, GitHub
    /// only.
    Online { gateway: bool },
    /// The release tagged `tag` (`v0.20.5`), from GitHub. The daemon bundle is for a version, the
    /// server's, rather than the latest.
    Tag(String),
    /// A folder holding the assets and `SHA256SUMS`, copied from an online machine.
    Dir(PathBuf),
}

impl ReleaseSource {
    fn bases(&self) -> Vec<String> {
        match self {
            Self::Online { gateway: true } => vec![GATEWAY_LATEST.into(), GITHUB_LATEST.into()],
            Self::Online { gateway: false } => vec![GITHUB_LATEST.into()],
            Self::Tag(tag) => vec![format!("{GITHUB_RELEASES}/{tag}")],
            Self::Dir(_) => Vec::new(),
        }
    }

    /// Fetch `asset` into `dest_dir` and check it against the release's checksum. The file is
    /// streamed to disk as it arrives, since an image archive runs to hundreds of megabytes, and
    /// takes its name only once its checksum matches. An unreachable source falls through to the
    /// next one; a checksum mismatch stops, since something altered the file on the way.
    pub async fn fetch(&self, asset: &str, dest_dir: &Path) -> Result<PathBuf, StepError> {
        let dest = dest_dir.join(asset);
        let part = dest_dir.join(format!("{asset}.part"));
        if let Self::Dir(dir) = self {
            let sums = std::fs::read_to_string(dir.join(CHECKSUMS_ASSET)).map_err(|e| {
                StepError::new(
                    InstallFailure::ChecksumMismatch,
                    format!("no {CHECKSUMS_ASSET} in {}: {e}", dir.display()),
                )
            })?;
            let mut source = std::fs::File::open(dir.join(asset)).map_err(|e| {
                StepError::new(
                    InstallFailure::WriteFailed,
                    format!("can't read {asset} from {}: {e}", dir.display()),
                )
            })?;
            let mut sink = HashingFile::create(&part)?;
            std::io::copy(&mut source, &mut sink).map_err(|e| write_failed(&part, e))?;
            return sink.finish(&sums, asset, &dest);
        }

        let client = crate::server::shared::outbound::client(
            crate::server::shared::outbound::OutboundConnection::InstallerDownload,
        )
        .build()
        .map_err(|e| StepError::new(InstallFailure::DownloadFailed(NetworkProblem::Connect), e))?;
        let mut last = None;
        for base in self.bases() {
            match fetch_from(&client, &base, asset, &part).await {
                Ok((sums, sink)) => return sink.finish(&sums, asset, &dest),
                Err(Fetch::Write(err)) => return Err(err),
                Err(Fetch::Network(problem, detail)) => {
                    println!("    {base} failed: {detail}");
                    last = Some((problem, detail));
                }
            }
        }
        let _ = std::fs::remove_file(&part);
        let (problem, detail) = last.unwrap_or((NetworkProblem::Connect, "no source".into()));
        Err(StepError::new(
            InstallFailure::DownloadFailed(problem),
            detail,
        ))
    }
}

/// The latest release's tag (`v0.20.5`), from where GitHub redirects `releases/latest`. The air-gapped
/// server download takes the server from `latest`, and the daemon bundle has to match it.
pub async fn latest_tag() -> Result<String, StepError> {
    use crate::server::shared::outbound::{OutboundConnection, Redirects, client};
    let failed =
        |problem, detail: String| StepError::new(InstallFailure::DownloadFailed(problem), detail);
    let http = client(OutboundConnection::InstallerDownload)
        .redirects(Redirects::None)
        .build()
        .map_err(|e| failed(NetworkProblem::Connect, e.to_string()))?;
    let url = "https://github.com/scanopy/scanopy/releases/latest";
    let response = http
        .get(url)
        .send()
        .await
        .map_err(|e| failed(NetworkProblem::from_transport(&e), error_chain(&e)))?;
    response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|location| location.to_str().ok())
        .and_then(|location| location.rsplit('/').next())
        .filter(|tag| tag.starts_with('v'))
        .map(str::to_string)
        .ok_or_else(|| {
            failed(
                NetworkProblem::from_status(response.status()),
                format!("{url} answered {} with no release", response.status()),
            )
        })
}

/// Why one source's download stopped: the network, which the next source may get past, or this
/// machine's disk, which it won't.
enum Fetch {
    Network(NetworkProblem, String),
    Write(StepError),
}

/// Fetches the release's checksums, then streams `asset` into `part`.
async fn fetch_from(
    client: &crate::server::shared::outbound::Client,
    base: &str,
    asset: &str,
    part: &Path,
) -> Result<(String, HashingFile), Fetch> {
    let get = |name: &str| {
        let url = format!("{base}/{name}");
        async move {
            let response =
                client.get(&url).send().await.map_err(|e| {
                    Fetch::Network(NetworkProblem::from_transport(&e), error_chain(&e))
                })?;
            let status = response.status();
            if !status.is_success() {
                return Err(Fetch::Network(
                    NetworkProblem::from_status(status),
                    format!("{url} returned {status}"),
                ));
            }
            Ok(response)
        }
    };
    let sums = get(CHECKSUMS_ASSET)
        .await?
        .text()
        .await
        .map_err(|e| Fetch::Network(NetworkProblem::from_transport(&e), error_chain(&e)))?;
    let mut response = get(asset).await?;
    let mut sink = HashingFile::create(part).map_err(Fetch::Write)?;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| Fetch::Network(NetworkProblem::from_transport(&e), error_chain(&e)))?
    {
        std::io::Write::write_all(&mut sink, &chunk)
            .map_err(|e| Fetch::Write(write_failed(part, e)))?;
    }
    Ok((sums, sink))
}

/// A file being written under a temporary name, hashed as it is written.
struct HashingFile {
    file: std::fs::File,
    path: PathBuf,
    hasher: Sha256,
}

impl HashingFile {
    fn create(path: &Path) -> Result<Self, StepError> {
        let file = std::fs::File::create(path).map_err(|e| write_failed(path, e))?;
        Ok(Self {
            file,
            path: path.to_path_buf(),
            hasher: Sha256::new(),
        })
    }

    /// Checks the written bytes against `asset`'s digest in `sums` and moves the file to `dest`.
    /// A mismatch removes it, so no altered file is left where an install would read it.
    fn finish(mut self, sums: &str, asset: &str, dest: &Path) -> Result<PathBuf, StepError> {
        std::io::Write::flush(&mut self.file).map_err(|e| write_failed(&self.path, e))?;
        let actual = hex::encode(self.hasher.finalize_reset());
        if let Err(err) = verify(sums, asset, &actual) {
            let _ = std::fs::remove_file(&self.path);
            return Err(err);
        }
        std::fs::rename(&self.path, dest).map_err(|e| write_failed(dest, e))?;
        Ok(dest.to_path_buf())
    }
}

impl std::io::Write for HashingFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.file.write(buf)?;
        self.hasher.update(&buf[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

/// The expected digest of `asset` in a `sha256sum` file (`<hex>  <name>` or `<hex> *<name>`).
fn expected_digest<'a>(sums: &'a str, asset: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (digest, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim_start().trim_start_matches('*');
        (name == asset).then_some(digest)
    })
}

fn verify(sums: &str, asset: &str, actual: &str) -> Result<(), StepError> {
    let Some(expected) = expected_digest(sums, asset) else {
        return Err(StepError::new(
            InstallFailure::ChecksumMismatch,
            format!("{CHECKSUMS_ASSET} lists no {asset}"),
        ));
    };
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(StepError::new(
            InstallFailure::ChecksumMismatch,
            format!("{asset} has SHA-256 {actual}, the release lists {expected}"),
        ));
    }
    Ok(())
}

fn write_failed(path: &Path, e: std::io::Error) -> StepError {
    StepError::new(
        InstallFailure::WriteFailed,
        format!("can't write {}: {e}", path.display()),
    )
}

/// Names a folder of release assets that installs use in place of the release, so a local build is
/// tested before it ships. `--release-dir` on the install commands overrides it.
pub const RELEASE_DIR_ENV: &str = "SCANOPY_RELEASE_DIR";

/// The release folder from `flag`, else from [`RELEASE_DIR_ENV`].
#[allow(
    clippy::disallowed_methods,
    reason = "Not a config setting: it has no file form"
)]
pub fn release_dir(flag: Option<&Path>) -> Option<PathBuf> {
    flag.map(Path::to_path_buf)
        .or_else(|| std::env::var_os(RELEASE_DIR_ENV).map(PathBuf::from))
}

/// Points each release download in `script` at the file of that name in `dir`, when `dir` holds
/// one. The install scripts fetch from the release themselves, so this is how a script installs
/// a local build. A URL whose name the script completes at run time (`…-linux-$ARCH`) names no
/// file here and stays as it is.
pub fn localize_downloads(script: &str, dir: &Path) -> String {
    let mut out = script.to_string();
    for base in [GATEWAY_LATEST, GITHUB_LATEST] {
        let prefix = format!("{base}/");
        let mut rewritten = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(at) = rest.find(&prefix) {
            rewritten.push_str(&rest[..at]);
            let after = &rest[at + prefix.len()..];
            let len = after
                .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')))
                .unwrap_or(after.len());
            let name = &after[..len];
            let local = dir.join(name);
            match (!name.is_empty() && local.is_file())
                .then(|| url::Url::from_file_path(&local).ok())
                .flatten()
            {
                Some(file_url) => rewritten.push_str(file_url.as_str()),
                None => {
                    rewritten.push_str(&prefix);
                    rewritten.push_str(name);
                }
            }
            rest = &after[len..];
        }
        rewritten.push_str(rest);
        out = rewritten;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_of_a_local_file_reads_the_file_and_others_stay_online() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("scanopy-server-windows-amd64.exe"), b"x").unwrap();
        let script = format!(
            "iwr -Uri \"{GATEWAY_LATEST}/scanopy-server-windows-amd64.exe\"; \
             iwr -Uri \"{GITHUB_LATEST}/scanopy-server-windows-amd64.exe\"; \
             curl \"{GATEWAY_LATEST}/scanopy-server-linux-$ARCH\"; \
             iwr -Uri \"{GATEWAY_LATEST}/scanopy-daemon-windows-amd64.exe\""
        );
        let local = url::Url::from_file_path(dir.path().join("scanopy-server-windows-amd64.exe"))
            .unwrap()
            .to_string();

        let out = localize_downloads(&script, dir.path());

        assert_eq!(out.matches(&local).count(), 2);
        assert!(out.contains(&format!("{GATEWAY_LATEST}/scanopy-server-linux-$ARCH")));
        assert!(out.contains(&format!(
            "{GATEWAY_LATEST}/scanopy-daemon-windows-amd64.exe"
        )));
    }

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
        assert!(!dest.path().join("scanopy-daemon-linux-amd64.part").exists());
    }

    #[test]
    fn the_binary_mode_marker_is_read() {
        let sums = "abc  scanopy-a\ndef *scanopy-b\n";
        assert_eq!(expected_digest(sums, "scanopy-b"), Some("def"));
        assert_eq!(expected_digest(sums, "scanopy-c"), None);
    }
}
