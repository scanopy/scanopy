//! `scanopy daemon download`: on a machine with internet access, download the daemon bundle for
//! the server's release into a `daemon-bundle` folder. A daemon host with no outbound access
//! installs from a copy of the folder, and a self-hosted server gives it to such hosts.
//!
//! With the daemon's key, the download reports its stages to the daemon's server, so the setup
//! wizard shows where it stopped.

use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Args;

use crate::installer::bundle::{BundleSettings, DockerCli, DockerForImages, DownloadBundle};
use crate::installer::download::ReleaseSource;
use crate::installer::report::InstallTarget;
use crate::installer::runner::{Install, InstallContext, Platform, Reporter, failure_line};
use crate::server::daemons::r#impl::install_artifacts::DAEMON_BUNDLE_FOLDER;

#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct DaemonDownloadArgs {
    /// The release to download, which is the server's (`v0.20.5`).
    #[arg(long)]
    pub tag: String,
    /// The daemon's server, which the download reports its progress to.
    #[arg(long, requires = "daemon_api_key")]
    pub server_url: Option<String>,
    /// The daemon's key. Without it, the download reports nothing.
    #[arg(long, requires = "server_url")]
    pub daemon_api_key: Option<String>,
    /// Accept the server's self-signed certificate when reporting.
    #[arg(long)]
    pub allow_self_signed_certs: bool,
    /// Copy the release files from a folder holding them and their `SHA256SUMS` instead of
    /// downloading. A local build is tested this way before it is released. Defaults to
    /// `SCANOPY_RELEASE_DIR`.
    #[arg(long, hide = true)]
    pub release_dir: Option<PathBuf>,
}

impl DaemonDownloadArgs {
    /// The command's flags, each value quoted by `quote`.
    ///
    /// Exhaustive destructure (no `..`): a new flag fails to compile until it is rendered or bound
    /// to `_` with the reason it can't be.
    pub fn render_flags(&self, quote: impl Fn(&str) -> String) -> String {
        let Self {
            tag,
            server_url,
            daemon_api_key,
            allow_self_signed_certs,
            // A path on the machine running the download, so never part of the command shown.
            release_dir: _,
        } = self;
        let mut flags = vec![format!("--tag {}", quote(tag))];
        if let Some(url) = server_url {
            flags.push(format!("--server-url {}", quote(url)));
        }
        if let Some(key) = daemon_api_key {
            flags.push(format!("--daemon-api-key {}", quote(key)));
        }
        if *allow_self_signed_certs {
            flags.push("--allow-self-signed-certs".to_string());
        }
        flags.join(" ")
    }
}

/// What the download's steps read.
pub struct DaemonDownload {
    source: ReleaseSource,
    tag: String,
    parent: PathBuf,
    docker: DockerCli,
}

impl BundleSettings for DaemonDownload {
    fn docker(&self) -> &DockerCli {
        &self.docker
    }
    fn bundle_source(&self) -> &ReleaseSource {
        &self.source
    }
    fn bundle_tag(&self) -> &str {
        &self.tag
    }
    fn bundle_parent(&self) -> &Path {
        &self.parent
    }
}

fn steps() -> Install<DaemonDownload> {
    Install {
        target: InstallTarget::Daemon,
        steps: vec![Box::new(DockerForImages), Box::new(DownloadBundle)],
    }
}

fn reporter(args: &DaemonDownloadArgs) -> Option<Box<dyn Reporter>> {
    super::install::server_reporter(
        args.server_url.as_deref()?,
        args.daemon_api_key.as_deref()?,
        args.allow_self_signed_certs,
        None,
    )
}

/// Download the daemon bundle: `scanopy daemon download`.
pub async fn run_download(args: DaemonDownloadArgs) -> Result<()> {
    let source = match crate::installer::download::release_dir(args.release_dir.as_deref()) {
        Some(dir) => ReleaseSource::Dir(dir),
        None => ReleaseSource::Tag(args.tag.clone()),
    };
    let mut ctx = InstallContext {
        settings: DaemonDownload {
            source,
            tag: args.tag.clone(),
            parent: PathBuf::from("."),
            docker: DockerCli::default(),
        },
        platform: Platform::current(),
        reporter: reporter(&args),
    };
    steps()
        .run(&mut ctx)
        .await
        .map_err(|e| anyhow::anyhow!(failure_line(&e, InstallTarget::Daemon)))?;
    println!(
        "Downloaded the daemon into {DAEMON_BUNDLE_FOLDER}. Copy that folder to the daemon's host, open a shell in it, and run the install command."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use clap::Parser;

    use super::*;
    use crate::installer::bundle::tests::{release_dir, stub_docker};
    use crate::installer::report::{
        InstallFailure, InstallOutcome, InstallReportRequest, InstallStage,
    };

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: DaemonDownloadArgs,
    }

    #[test]
    fn the_rendered_download_command_parses_back_to_the_same_args() {
        let args = DaemonDownloadArgs {
            tag: "v0.20.5".to_string(),
            server_url: Some("https://scanopy.example.com".to_string()),
            daemon_api_key: Some("key".to_string()),
            allow_self_signed_certs: true,
            release_dir: None,
        };
        let line = format!("scanopy {}", args.render_flags(|v| v.to_string()));
        let parsed = Cli::try_parse_from(line.split_whitespace()).unwrap().args;
        assert_eq!(parsed, args);
    }

    struct Recorder(Arc<Mutex<Vec<InstallReportRequest>>>);

    #[async_trait]
    impl Reporter for Recorder {
        async fn report(&self, report: InstallReportRequest) {
            self.0.lock().unwrap().push(report);
        }
    }

    async fn run(docker: DockerCli) -> (Vec<InstallReportRequest>, tempfile::TempDir) {
        let release = release_dir(None);
        let out = tempfile::tempdir().unwrap();
        let reports = Arc::new(Mutex::new(Vec::new()));
        let mut ctx = InstallContext {
            settings: DaemonDownload {
                source: ReleaseSource::Dir(release.path().to_path_buf()),
                tag: "v0.20.5".to_string(),
                parent: out.path().to_path_buf(),
                docker,
            },
            platform: Platform {
                elevated: false,
                interactive: false,
            },
            reporter: Some(Box::new(Recorder(reports.clone()))),
        };
        let _ = steps().run(&mut ctx).await;
        // Each stage's start is also reported as running; these tests check how stages end.
        let reports = reports
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.outcome != InstallOutcome::Running)
            .copied()
            .collect();
        (reports, out)
    }

    #[tokio::test]
    async fn a_download_without_docker_reports_it_and_downloads_nothing() {
        let (reports, out) = run(DockerCli {
            program: PathBuf::from("/nonexistent/docker"),
        })
        .await;
        assert_eq!(
            reports,
            vec![InstallReportRequest {
                stage: InstallStage::Preflight,
                outcome: InstallOutcome::Failed(InstallFailure::DockerMissing),
            }]
        );
        assert!(!out.path().join(DAEMON_BUNDLE_FOLDER).exists());
    }

    #[tokio::test]
    async fn a_download_reports_each_stage_reached() {
        let dir = tempfile::tempdir().unwrap();
        let (reports, _out) = run(stub_docker(dir.path())).await;
        let reached: Vec<_> = reports
            .iter()
            .map(|r| (r.stage, r.outcome == InstallOutcome::Reached))
            .collect();
        assert_eq!(
            reached,
            vec![
                (InstallStage::Preflight, true),
                (InstallStage::Download, true)
            ]
        );
    }
}
