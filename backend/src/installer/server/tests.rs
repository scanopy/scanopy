use clap::Parser;

use super::*;
use crate::installer::cli::{Cli, ServerCommand, Target};
use crate::server::config::ServerCli;
use crate::server::license::install_artifacts::ExternalDatabase;

fn args(extra: &[&str]) -> ServerInstallArgs {
    let cli = Cli::try_parse_from(
        ["scanopy", "server", "install", "--license-key", "key"]
            .into_iter()
            .chain(extra.iter().copied()),
    )
    .unwrap();
    let Target::Server(ServerCommand::Install(args)) = cli.target else {
        panic!("expected server install");
    };
    args
}

fn fetched(settings: ServerInstallSettings) -> ServerInstall {
    ServerInstall {
        args: args(&[
            "--database-password",
            "p@ss word",
            "--smtp-password",
            "smtp",
        ]),
        license_key: "key".to_string(),
        fetched: Some(FetchedInstall {
            instance_id: Some(uuid::Uuid::from_u128(7)),
            settings,
        }),
        instance_id: Default::default(),
    }
}

/// The env file the CLI's script writes, read back as the server reads its flags.
fn env_of(script: &str) -> ServerCli {
    use clap::CommandFactory;
    let command = ServerCli::command();
    let known = |flag: &str| command.get_arguments().any(|a| a.get_long() == Some(flag));
    let lines: Vec<(String, String)> = script
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| key.starts_with("SCANOPY_"))
        .map(|(key, value)| {
            let flag = key
                .trim_start_matches("SCANOPY_")
                .to_lowercase()
                .replace('_', "-");
            (flag, value.to_string())
        })
        .filter(|(flag, _)| known(flag))
        .map(|(flag, value)| (format!("--{flag}"), value))
        .collect();
    let argv = std::iter::once("scanopy-server".to_string())
        .chain(lines.into_iter().flat_map(|(flag, value)| [flag, value]));
    ServerCli::try_parse_from(argv).unwrap()
}

/// The CLI's script carries the real key, passwords and instance id where the browser's command
/// carries placeholders, and the server parses them back.
#[test]
fn the_cli_renders_the_real_values_into_the_server_s_flags() {
    let install = fetched(ServerInstallSettings {
        smtp_relay: Some("smtp.example".into()),
        smtp_username: Some("scanopy".into()),
        external_database: Some(ExternalDatabase {
            host: "db.internal".into(),
            port: None,
            name: "scanopy".into(),
            username: "scanopy".into(),
        }),
        ..Default::default()
    });
    let cli = env_of(&install.script().unwrap());
    assert_eq!(cli.license_key.as_deref(), Some("key"));
    assert_eq!(cli.instance_id, Some(uuid::Uuid::from_u128(7)));
    assert_eq!(cli.smtp_password.as_deref(), Some("smtp"));
    let url = url::Url::parse(cli.database_url.as_deref().unwrap()).unwrap();
    assert_eq!(
        urlencoding::decode(url.password().unwrap()).unwrap(),
        "p@ss word"
    );
}

/// A setup that names a password the command lacks stops before anything is installed.
#[test]
fn a_setup_needing_a_password_the_command_lacks_is_refused() {
    let settings = ServerInstallSettings {
        external_database: Some(ExternalDatabase {
            host: "db.internal".into(),
            port: None,
            name: "scanopy".into(),
            username: "scanopy".into(),
        }),
        ..Default::default()
    };
    assert_eq!(
        missing_secret(&settings, &args(&[])),
        Some("--database-password")
    );
    assert_eq!(
        missing_secret(&settings, &args(&["--database-password", "p"])),
        None
    );
}

/// An air-gapped install reads the setup `scanopy server download` left in the folder, makes no
/// report, and runs the offline script, which reads the folder's files.
#[tokio::test]
async fn an_air_gapped_install_reads_its_setup_from_the_copied_folder() {
    let folder = tempfile::tempdir().unwrap();
    let setup = ServerInstallSettings {
        public_url: Some("https://scanopy.example.com".to_string()),
        air_gapped: true,
        os: if cfg!(windows) {
            ServerOs::Windows
        } else {
            ServerOs::Linux
        },
        ..Default::default()
    };
    std::fs::write(
        folder.path().join(download::SETTINGS_FILE),
        serde_json::to_vec(&setup).unwrap(),
    )
    .unwrap();
    let release_dir = folder.path().to_str().unwrap();
    let settings = ServerInstall {
        args: args(&["--docker", "--release-dir", release_dir]),
        license_key: "key".to_string(),
        fetched: None,
        instance_id: Default::default(),
    };
    assert!(settings.offline_folder().is_some());
    let mut ctx = InstallContext {
        platform: Platform::current(),
        reporter: None,
        settings,
    };
    LoadSettings.run(&mut ctx).await.unwrap();
    let fetched = ctx.settings.fetched.as_ref().unwrap();
    assert_eq!(fetched.settings, setup);
    assert_eq!(fetched.instance_id, None);

    let offline = render_server_install(
        &setup,
        DownloadSource::Scarf,
        None,
        &ServerInstallValues {
            license_key: "key".to_string(),
            ..ServerInstallValues::placeholders()
        },
    );
    let expected = offline
        .command(InstallMethod::Compose)
        .map(|command| command.install.clone());
    assert!(expected.is_some());
    assert_eq!(ctx.settings.script(), expected);
}

#[test]
fn a_folder_downloaded_for_another_host_is_refused() {
    let setup = ServerInstallSettings {
        air_gapped: true,
        arch: crate::server::license::install_artifacts::ServerArch::Arm64,
        ..Default::default()
    };
    assert!(
        setup
            .offline_host_mismatch(InstallMethod::Compose, "x86_64", None)
            .is_some()
    );
    assert!(
        setup
            .offline_host_mismatch(InstallMethod::Compose, "aarch64", None)
            .is_none()
    );
    let release =
        os_release_id("PRETTY_NAME=\"Debian GNU/Linux 12\"\nID=debian\nVERSION_ID=\"12\"\n");
    assert_eq!(release.as_deref(), Some("debian 12"));
}

/// The copied folder's install command carries no key: the folder holds the one the download
/// wrote, readable by its owner only. A folder without the setup isn't a copied folder, so that
/// install goes online and needs `--license-key`.
#[test]
fn a_copied_folder_supplies_the_key_its_install_command_leaves_out() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join(download::SETTINGS_FILE), b"{}").unwrap();
    download::write_private(
        &folder.path().join(download::LICENSE_KEY_FILE),
        b"air-gapped-key",
    )
    .unwrap();
    let cli = Cli::try_parse_from([
        "scanopy",
        "server",
        "install",
        "--release-dir",
        folder.path().to_str().unwrap(),
    ])
    .unwrap();
    let Target::Server(ServerCommand::Install(args)) = cli.target else {
        panic!("expected server install");
    };
    assert_eq!(args.license_key, None);
    let found = offline_folder(&args).expect("the folder holds the setup");
    assert_eq!(
        download::read_license_key(&found).unwrap(),
        "air-gapped-key"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(found.join(download::LICENSE_KEY_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "only the owner reads the key");
    }

    let empty = tempfile::tempdir().unwrap();
    let online = ServerInstallArgs {
        release_dir: Some(empty.path().to_path_buf()),
        ..args
    };
    assert!(offline_folder(&online).is_none());
}

/// A script reaches the shell on its input. Its commands can't read the rest of it, and its exit
/// status is the install's.
#[cfg(unix)]
#[test]
fn a_script_on_the_shells_input_runs_whole() {
    let run = |script: &str| {
        let mut child = script_command().stdout(Stdio::piped()).spawn().unwrap();
        send_script(&mut child, script).unwrap();
        let out = child.wait_with_output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    let (ok, out) = run("set -e\ncat\necho \"it's here\"");
    assert!(ok && out == "it's here\n", "{out}");
    let (ok, out) = run("set -e\necho one\nfalse\necho two");
    assert!(!ok && out == "one\n", "{out}");
}
