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
        existing: Default::default(),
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
        existing: Default::default(),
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
fn a_release_without_packaged_postgresql_is_refused_by_name() {
    let release =
        os_release_id("PRETTY_NAME=\"Debian GNU/Linux 12\"\nID=debian\nVERSION_ID=\"12\"\n");
    assert_eq!(release.as_deref(), Some("debian 12"));
    assert!(postgresql_file(release.as_deref()).is_ok());
    for release in [Some("fedora 43"), None] {
        let err = postgresql_file(release).unwrap_err();
        assert_eq!(err.failure, InstallFailure::PostgresqlMissing);
    }
}

/// The copied folder's install command carries no key: the folder holds the one the download
/// wrote, readable by its owner only. A folder without the setup isn't a copied folder, so that
/// install goes online and needs `--license-key`.
#[test]
fn a_copied_folder_supplies_the_key_its_install_command_leaves_out() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join(download::SETTINGS_FILE), b"{}").unwrap();
    // A key file left readable by everyone becomes private too.
    std::fs::write(folder.path().join(download::LICENSE_KEY_FILE), b"old").unwrap();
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

fn compose_server(folder: &std::path::Path) -> InstalledServer {
    InstalledServer::Compose {
        project: "scanopy".to_string(),
        files: vec![folder.join(COMPOSE_FILE)],
    }
}

fn setup_of(id: Option<u128>) -> FetchedInstall {
    FetchedInstall {
        instance_id: id.map(uuid::Uuid::from_u128),
        settings: Default::default(),
    }
}

/// The settings file keeps every id a server was installed with, the latest first, through one
/// reinstall after another. Scanopy Cloud knows a server reinstalled on its own data by its first.
#[test]
fn the_settings_file_keeps_the_ids_of_earlier_installs() {
    let folder = tempfile::tempdir().unwrap();
    let env_file = folder.path().join("server.env");
    let id = uuid::Uuid::from_u128;
    let mut ids = Vec::new();
    for (latest, expected) in [
        (1, vec![id(1)]),
        (2, vec![id(2), id(1)]),
        (3, vec![id(3), id(2), id(1)]),
        // A repeat that found the server by its first id.
        (1, vec![id(1), id(3), id(2)]),
    ] {
        let mut install = fetched(ServerInstallSettings::default());
        install.args.docker = true;
        install.fetched = Some(setup_of(Some(latest)));
        install.existing.instance_ids = ids;
        std::fs::write(&env_file, install.script().unwrap()).unwrap();
        ids = instance_ids(&env_file);
        assert_eq!(ids, expected);
    }
}

/// An installed server, running or not, takes only a setup saved for it. A host without one takes
/// any.
#[test]
fn an_installed_server_takes_only_its_own_setup() {
    let mut existing = ExistingServer {
        installed: Some(compose_server(std::path::Path::new("/srv/scanopy"))),
        instance_ids: vec![uuid::Uuid::from_u128(2), uuid::Uuid::from_u128(1)],
    };
    assert!(existing.accepts(&setup_of(Some(2))));
    assert!(existing.accepts(&setup_of(Some(1))));
    assert!(!existing.accepts(&setup_of(Some(3))));
    assert!(!existing.accepts(&setup_of(None)));
    existing.installed = None;
    assert!(existing.accepts(&setup_of(Some(3))));
}

/// The command for one method stops on a host whose server was installed by the other.
#[test]
fn the_other_install_method_is_refused() {
    let servers = [
        compose_server(std::path::Path::new("/srv/scanopy")),
        InstalledServer::Binary {
            binary: "/opt/scanopy/scanopy-server".into(),
        },
    ];
    for server in servers {
        let method = server.method();
        let existing = ExistingServer {
            installed: Some(server),
            ..Default::default()
        };
        for wanted in [InstallMethod::Compose, InstallMethod::Binary] {
            assert_eq!(existing.check_method(wanted).is_ok(), wanted == method);
        }
    }
}

/// A repeat Compose install writes to the installed server's folder, where its database password
/// is, whatever folder it runs from.
#[test]
fn a_repeat_compose_install_goes_to_the_installed_folder() {
    for air_gapped in [false, true] {
        let mut install = fetched(ServerInstallSettings {
            air_gapped,
            ..Default::default()
        });
        install.args.docker = true;
        assert!(!install.script().unwrap().contains("/srv/its folder"));
        install.existing.installed = Some(compose_server(std::path::Path::new("/srv/its folder")));
        let script = install.script().unwrap();
        let enters = script.find("cd '/srv/its folder'").unwrap();
        assert!(enters < script.find("POSTGRES_PASSWORD").unwrap());
    }
}

/// A folder downloaded for one air-gapped server doesn't install over another one.
#[tokio::test]
async fn a_copied_folder_for_another_server_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let id = uuid::Uuid::from_u128;
    let setup = CopiedSetup {
        instance_id: Some(id(5)),
        settings: ServerInstallSettings {
            air_gapped: true,
            os: if cfg!(windows) {
                ServerOs::Windows
            } else {
                ServerOs::Linux
            },
            ..Default::default()
        },
    };
    std::fs::write(
        folder.path().join(download::SETTINGS_FILE),
        serde_json::to_vec(&setup).unwrap(),
    )
    .unwrap();
    for (installed, ids, allowed) in [
        (true, vec![id(5)], true),
        (true, vec![id(6)], false),
        // Installed by a release that recorded no id.
        (true, vec![], false),
        (false, vec![id(6)], true),
    ] {
        let mut install = fetched(Default::default());
        install.args.release_dir = Some(folder.path().to_path_buf());
        install.existing = ExistingServer {
            installed: installed.then(|| compose_server(folder.path())),
            instance_ids: ids,
        };
        let mut ctx = InstallContext {
            platform: Platform::current(),
            reporter: None,
            settings: install,
        };
        let loaded = LoadSettings.run(&mut ctx).await;
        assert_eq!(loaded.is_ok(), allowed);
        if let Err(err) = loaded {
            assert_eq!(err.failure, InstallFailure::ServerInstalled);
        }
    }
}
