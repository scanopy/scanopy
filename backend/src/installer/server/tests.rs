use clap::Parser;

use super::*;
use crate::installer::cli::{Cli, ServerCommand, Target};
use crate::server::license::install_artifacts::ExternalDatabase;

/// The server OS whose install script these tests read: Windows on Windows, Linux on every other host.
const HOST_OS: ServerOs = if cfg!(windows) {
    ServerOs::Windows
} else {
    ServerOs::Linux
};

/// Docker Compose, except on Windows, where a server installs only as a service.
const HOST_USES_DOCKER: bool = !cfg!(windows);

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
            "it's $mtp",
        ]),
        license_key: "key".to_string(),
        key_from_command: true,
        new_database_password: "generated".to_string(),
        fetched: Some(FetchedInstall {
            instance_id: Some(uuid::Uuid::from_u128(7)),
            settings,
        }),
        existing: Default::default(),
        instance_id: Default::default(),
    }
}

/// The settings file the CLI's script writes.
fn written(script: &str) -> SettingsFile {
    use base64ct::Encoding;
    let marker = if cfg!(windows) {
        "FromBase64String('"
    } else {
        "XXXXXX\")\"\necho '"
    };
    let start = script.find(marker).unwrap() + marker.len();
    let end = start + script[start..].find('\'').unwrap();
    let text = base64ct::Base64::decode_vec(&script[start..end]).unwrap();
    SettingsFile::parse(&String::from_utf8(text).unwrap())
}

/// The CLI's script carries the real key, passwords and instance id where the browser's command
/// carries placeholders, and the server parses them back.
#[test]
fn the_cli_renders_the_real_values_into_the_server_s_flags() {
    let install = fetched(ServerInstallSettings {
        os: HOST_OS,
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
    let file = written(&install.script().unwrap());
    let get = |setting: InstallerSetting| file.get(&setting.env_var()).unwrap();
    assert_eq!(get(InstallerSetting::LicenseKey), "key");
    assert_eq!(
        get(InstallerSetting::InstanceId),
        uuid::Uuid::from_u128(7).to_string()
    );
    assert_eq!(get(InstallerSetting::SmtpPassword), "it's $mtp");
    let url = url::Url::parse(get(InstallerSetting::DatabaseUrl)).unwrap();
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
        os: HOST_OS,
        ..Default::default()
    };
    std::fs::write(
        folder.path().join(download::SETTINGS_FILE),
        serde_json::to_vec(&setup).unwrap(),
    )
    .unwrap();
    let release_dir = folder.path().to_str().unwrap();
    let settings = ServerInstall {
        args: ServerInstallArgs {
            docker: HOST_USES_DOCKER,
            ..args(&["--release-dir", release_dir])
        },
        license_key: "key".to_string(),
        key_from_command: false,
        new_database_password: "generated".to_string(),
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
            local_database_password: "generated".to_string(),
            ..ServerInstallValues::placeholders()
        },
    );
    let expected = offline
        .command(InstallMethod::from_docker(HOST_USES_DOCKER))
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
        assert_eq!(err.failure, InstallFailure::PostgresqlNotReady);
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
    InstalledServer::Compose(ComposeStack::from_docker(
        "scanopy",
        &[folder.join(COMPOSE_FILE)],
    ))
}

/// An earlier install whose settings file is `text`.
fn earlier(text: &str) -> EarlierInstall {
    EarlierInstall {
        settings: SettingsFile::parse(text),
        ..Default::default()
    }
}

/// An earlier install with `ids`, the latest first.
fn earlier_with_ids(ids: &[u128]) -> EarlierInstall {
    let line = |id: &u128| format!("SCANOPY_INSTANCE_ID={}\n", uuid::Uuid::from_u128(*id));
    let lines: Vec<String> = ids.iter().map(line).collect();
    // The server gets the last of two lines, and on Windows the first.
    earlier(&if cfg!(windows) {
        lines.concat()
    } else {
        lines.into_iter().rev().collect()
    })
}

fn setup_of(id: Option<u128>) -> FetchedInstall {
    FetchedInstall {
        instance_id: id.map(uuid::Uuid::from_u128),
        settings: ServerInstallSettings {
            os: HOST_OS,
            ..Default::default()
        },
    }
}

/// The settings file keeps every id a server was installed with, the latest first, through one
/// reinstall after another. Scanopy Cloud knows a server reinstalled on its own data by its first.
#[test]
fn the_settings_file_keeps_the_ids_of_earlier_installs() {
    let id = uuid::Uuid::from_u128;
    let mut file: Option<SettingsFile> = None;
    for (latest, expected) in [
        (1, vec![id(1)]),
        (2, vec![id(2), id(1)]),
        (3, vec![id(3), id(2), id(1)]),
        // A repeat that found the server by its first id.
        (1, vec![id(1), id(3), id(2)]),
    ] {
        let mut install = fetched(ServerInstallSettings::default());
        install.args.docker = HOST_USES_DOCKER;
        install.fetched = Some(setup_of(Some(latest)));
        install.existing.earlier = file.map(|settings| EarlierInstall {
            settings,
            ..Default::default()
        });
        let new = written(&install.script().unwrap());
        assert_eq!(new.instance_ids(), expected);
        file = Some(new);
    }
}

/// An installed server, running or not, takes only a setup saved for it. A host without one takes
/// any.
#[test]
fn an_installed_server_takes_only_its_own_setup() {
    let mut existing = ExistingServer {
        installed: Some(compose_server(std::path::Path::new("/srv/scanopy"))),
        earlier: Some(earlier_with_ids(&[2, 1])),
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
        let files = [std::path::Path::new("/srv/its folder").join(COMPOSE_FILE)];
        install.existing.earlier = Some(EarlierInstall {
            stack: Some(ComposeStack::from_docker("scanopy", &files)),
            ..Default::default()
        });
        let script = install.script().unwrap();
        let enters = script.find("cd '/srv/its folder'").unwrap();
        assert!(enters < script.find("readlink -f .env").unwrap());
    }
}

/// A folder downloaded for one air-gapped server doesn't install over another one.
#[tokio::test]
async fn a_copied_folder_for_another_server_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let setup = CopiedSetup {
        instance_id: Some(uuid::Uuid::from_u128(5)),
        settings: ServerInstallSettings {
            air_gapped: true,
            os: HOST_OS,
            ..Default::default()
        },
    };
    std::fs::write(
        folder.path().join(download::SETTINGS_FILE),
        serde_json::to_vec(&setup).unwrap(),
    )
    .unwrap();
    for (installed, ids, allowed) in [
        (true, vec![5], true),
        (true, vec![6], false),
        // Installed by a release that recorded no id.
        (true, vec![], false),
        (false, vec![6], true),
    ] {
        let mut install = fetched(Default::default());
        install.args.release_dir = Some(folder.path().to_path_buf());
        install.existing = ExistingServer {
            installed: installed.then(|| compose_server(folder.path())),
            earlier: Some(earlier_with_ids(&ids)),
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

/// A compose file an older release wrote stops an install it can't start, and the current one never
/// does.
#[test]
fn an_older_compose_file_stops_only_what_it_cannot_run() {
    let current = include_str!("../../../../docker-compose.commercial.yml");
    let plain = ServerInstallSettings::default();
    let external = ServerInstallSettings {
        external_database: Some(ExternalDatabase {
            host: "db.internal".into(),
            port: None,
            name: "scanopy".into(),
            username: "scanopy".into(),
        }),
        ..Default::default()
    };
    let air_gapped = ServerInstallSettings {
        air_gapped: true,
        integrated_daemon: true,
        ..Default::default()
    };
    for settings in [&plain, &external, &air_gapped] {
        for writes in [true, false] {
            assert_eq!(compose_lacks(current, settings, writes), None);
            assert_eq!(compose_lacks("", settings, writes), None);
        }
    }
    let before_env_file = "image: x/server:latest\n";
    assert!(compose_lacks(before_env_file, &plain, true).is_some());
    let before_external = "image: x/daemon:latest\nimage: x/server:latest\nenv_file: .env\n";
    assert!(compose_lacks(before_external, &external, true).is_some());
    assert!(compose_lacks(before_external, &plain, true).is_some());
    let from_secret = format!(
        "{before_external}scanopy-daemon SCANOPY_DATABASE_URL_FILE: /run/secrets/db {DAEMON_PROFILE}"
    );
    assert!(compose_lacks(&from_secret, &external, true).is_none());
    let old_image = "image: ghcr.io/scanopy/scanopy/server:latest\nenv_file: .env\n";
    assert!(compose_lacks(old_image, &plain, true).is_none());
    // The settings file staying doesn't bring the old image.
    assert!(compose_lacks(old_image, &air_gapped, false).is_some());
    assert!(compose_lacks(before_env_file, &external, false).is_none());
}

/// A server left behind by an uninstall, with `text` as its settings file.
fn after_uninstall(text: &str, docker: bool) -> ServerInstall {
    let mut install = fetched(ServerInstallSettings::default());
    install.args.docker = docker;
    let mut earlier = earlier(text);
    if docker {
        earlier.stack = Some(ComposeStack::from_settings(
            "/srv/scanopy".into(),
            &earlier.settings,
        ));
    }
    install.existing.earlier = Some(earlier);
    install
}

/// A settings file the install may not write stops it until the file names this setup. The message
/// lists everything at once: with its lines added, the next run leaves the file alone and goes on.
#[test]
fn a_kept_file_edited_as_told_passes_the_next_run() {
    let edited = "SCANOPY_INSTANCE_ID=00000000-0000-0000-0000-000000000001\n\
                  SCANOPY_LICENSE_KEY=old\nPOSTGRES_PASSWORD=p\nSCANOPY_METRICS_TOKEN=t\n";
    // v0.20.6 recorded no id and no hash.
    for text in [edited, "SCANOPY_LICENSE_KEY=old\n"] {
        for docker in [true, false] {
            let install = after_uninstall(text, docker);
            let err = install.check_kept_file().unwrap_err();
            assert_eq!(err.failure, InstallFailure::ServerInstalled);
            let add = install.lines_to_add().unwrap();
            for (key, _) in &add {
                assert!(err.detail.contains(key), "{}", err.detail);
            }
            let file = install.existing.earlier.unwrap().settings;
            let changed = if cfg!(windows) {
                format!("{}{text}", SettingsFile::default().with(&add).text())
            } else {
                file.with(&add).text().to_string()
            };
            let next = after_uninstall(&changed, docker);
            assert!(next.check_kept_file().is_ok());
            assert_eq!(next.lines_to_add().unwrap(), []);
            let (_, new) = next.new_settings().unwrap();
            let SettingsChange::Keep { differs } = new.change else {
                panic!("the install rewrites an edited file");
            };
            assert!(!differs.contains(&InstallerSetting::LicenseKey.env_var()));
        }
    }
}

/// A script reaches the shell on its input. Its commands can't read the rest of it, and its exit
/// status is the install's.
#[test]
fn a_script_on_the_shells_input_runs_whole() {
    let run = |script: &str| {
        let mut child = script_command().stdout(Stdio::piped()).spawn().unwrap();
        send_script(&mut child, script).unwrap();
        let out = child.wait_with_output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    if cfg!(unix) {
        let (ok, out) = run("set -e\ncat\necho \"it's here\"");
        assert!(ok && out == "it's here\n", "{out}");
        let (ok, out) = run("set -e\necho one\nfalse\necho two");
        assert!(!ok && out == "one\n", "{out}");
    }
}

#[test]
fn a_compose_files_secrets_are_found() {
    let text = "SCANOPY_LICENSE_KEY_FILE: /run/secrets/key\n- SCANOPY_DATABASE_URL_FILE=/x\nSCANOPY_PUBLIC_URL: y\n";
    assert_eq!(
        read_from_files(text),
        ["SCANOPY_LICENSE_KEY", "SCANOPY_DATABASE_URL"]
    );
}

/// A check that needs the setup can't pass before the setup is there.
#[tokio::test]
async fn checks_of_the_setup_fail_without_one() {
    let mut install = fetched(ServerInstallSettings::default());
    install.fetched = None;
    let mut ctx = InstallContext {
        platform: Platform::current(),
        reporter: None,
        settings: install,
    };
    let checks: [&dyn InstallStep<ServerInstall>; 4] = [
        &FolderMatchesHost,
        &CheckSecrets,
        &EarlierServerKept,
        &ComposeFileFits,
    ];
    for check in checks {
        let failure = check.run(&mut ctx).await.map_err(|e| e.failure);
        assert_eq!(
            failure,
            Err(InstallFailure::SettingsMissing),
            "{}",
            check.describe()
        );
    }
}

/// A comment can name a setting the server doesn't get. A `#` inside a value starts none.
#[test]
fn only_yaml_comments_are_left_out() {
    for (line, kept) in [
        ("# SCANOPY_LICENSE_KEY_FILE: /x", ""),
        ("  image: a # SCANOPY_LICENSE_KEY_FILE", "  image: a "),
        ("  url: http://host/#part", "  url: http://host/#part"),
        ("  name: \"a # b\" # c", "  name: \"a # b\" "),
        ("  name: \"a \\\" # b\"", "  name: \"a \\\" # b\""),
        ("  name: 'a # b'", "  name: 'a # b'"),
        ("  note: it's here # c", "  note: it's here "),
        ("  list: ['a # b'] # c", "  list: ['a # b'] "),
    ] {
        assert_eq!(without_comment(line), kept);
    }
}

/// A compose file that is there and can't be read can name settings the install would then miss.
#[test]
fn a_compose_file_that_cannot_be_read_stops_the_install() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_string_lossy().into_owned();
    let stack = ComposeStack::from_settings(path, &SettingsFile::default());
    assert_eq!(stack.text().unwrap(), "");
    std::fs::create_dir(folder.path().join(&stack.files[0])).unwrap();
    let err = stack.text().unwrap_err();
    assert_eq!(err.failure, InstallFailure::ReadFailed);
}

/// Another program can hold the server's port and never answer.
#[tokio::test(start_paused = true)]
async fn a_port_that_never_answers_does_not_hold_the_install() {
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = silent.local_addr().unwrap().port();
    let asked = tokio::time::timeout(HEALTH_WAIT, upgrade::ask_health(port)).await;
    assert!(matches!(asked, Ok(None)));
}

/// A refused install names the file its next run asks to change, also when that file is empty.
#[test]
fn a_refused_install_names_the_settings_file() {
    let folder = tempfile::tempdir().unwrap();
    let env = folder.path().join(".env");
    std::fs::write(&env, "\n").unwrap();
    let mut install = fetched(ServerInstallSettings::default());
    install.args.docker = true;
    install.existing.installed = Some(compose_server(folder.path()));
    install
        .existing
        .read_settings(&env, InstallMethod::Compose)
        .unwrap();
    let detail = install.refuse("the folder").detail;
    assert!(detail.contains(&env.display().to_string()), "{detail}");
}
