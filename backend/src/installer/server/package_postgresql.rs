//! `scanopy server package-postgresql`, hidden: saves PostgreSQL's packages for every release and
//! architecture an air-gapped binary server installs on, one archive each, into a folder. The
//! release job runs it on a machine with Docker and attaches the archives to the release, so the
//! air-gapped download fetches them and needs no Docker.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, bail};
use clap::Args;
use strum::IntoEnumIterator;

use crate::server::license::install_artifacts::{
    ServerArch, ServerDistro, postgresql_packages_script,
};

#[derive(Args, Debug)]
pub struct PackagePostgresqlArgs {
    /// The folder the archives go in.
    #[arg(long)]
    pub out: PathBuf,
}

pub fn run_package_postgresql(args: PackagePostgresqlArgs) -> Result<()> {
    std::fs::create_dir_all(&args.out)
        .with_context(|| format!("can't create {}", args.out.display()))?;
    let out = std::fs::canonicalize(&args.out)?;
    for distro in ServerDistro::iter() {
        for arch in ServerArch::iter() {
            let Some(asset) = distro.postgresql_asset(arch) else {
                continue;
            };
            let packages = tempfile::tempdir()?;
            let Some(script) =
                postgresql_packages_script(distro, arch, &packages.path().to_string_lossy())
            else {
                continue;
            };
            println!("==> {asset}");
            run("bash", &["-c", &script])?;
            let archive = out.join(&asset);
            run(
                "tar",
                &[
                    "-cf",
                    &archive.to_string_lossy(),
                    "-C",
                    &packages.path().to_string_lossy(),
                    ".",
                ],
            )?;
        }
    }
    Ok(())
}

fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program)
        .args(args)
        .status()
        .with_context(|| format!("couldn't run {program}"))?;
    if !status.success() {
        bail!("{program} exited with {status}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release the setup installs PostgreSQL on has both a script to build its archive and an
    /// asset name to fetch it by, so no air-gapped download asks for an archive no release has.
    #[test]
    fn every_packaged_release_has_an_archive_and_a_script() {
        for distro in ServerDistro::iter() {
            for arch in ServerArch::iter() {
                assert_eq!(
                    distro.postgresql_asset(arch).is_some(),
                    postgresql_packages_script(distro, arch, "/out").is_some(),
                    "{distro:?} {arch:?}"
                );
            }
        }
    }
}
