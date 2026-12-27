use super::*;
use crate::server::config::ServerConfig;
use crate::server::daemons::r#impl::install_artifacts::DaemonBundleFile;
use std::collections::HashMap;

fn settings() -> ServerInstallSettings {
    ServerInstallSettings {
        public_url: Some("https://scanopy.example.com".into()),
        use_secure_session_cookies: true,
        smtp_relay: Some("smtp.example.com".into()),
        smtp_port: Some(587),
        smtp_username: Some("scanopy@example.com".into()),
        smtp_email: Some("alerts@example.com".into()),
        disable_registration: true,
        server_admin_contact_email: Some("it@example.com".into()),
        snapshot_retention_days_override: Some(14),
        disable_update_check: true,
        disable_install_reports: false,
        disable_download_gateway: true,
        air_gapped: false,
        integrated_daemon: false,
        non_production: true,
        external_database: None,
        os: ServerOs::Linux,
        method: None,
        invites: Some(true),
        daemon_poll: Some(true),
    }
}

/// The `scanopy server install` flags an online command runs, parsed by the CLI. Splits on
/// spaces outside single quotes, the only quoting the command uses.
fn cli_install_args(command: &str) -> crate::installer::server::ServerInstallArgs {
    use crate::installer::cli::{Cli, ServerCommand, Target};
    use clap::Parser;
    let (_, flags) = command
        .split_once(" server install")
        .expect("the command runs the CLI");
    let mut words = vec![String::new()];
    let mut quoted = false;
    for c in flags.chars() {
        match c {
            '\'' => quoted = !quoted,
            ' ' if !quoted => words.push(String::new()),
            c => words.last_mut().unwrap().push(c),
        }
    }
    let argv = ["scanopy", "server", "install"]
        .into_iter()
        .map(str::to_string)
        .chain(words.into_iter().filter(|w| !w.is_empty()));
    match Cli::try_parse_from(argv).unwrap().target {
        Target::Server(ServerCommand::Install(args)) => args,
        _ => panic!("expected server install"),
    }
}

/// An online command installs through the CLI with the class, method and placeholders its
/// settings need, on both operating systems.
#[test]
fn an_online_command_runs_the_cli_with_the_settings_flags() {
    for os in [ServerOs::Linux, ServerOs::Windows] {
        let settings = ServerInstallSettings {
            os,
            external_database: Some(ExternalDatabase {
                host: "db.internal".into(),
                port: None,
                name: "scanopy".into(),
                username: "scanopy".into(),
            }),
            ..settings()
        };
        let artifacts = build_server_install_artifacts_with_license_server(
            &settings,
            DownloadSource::Github,
            None,
        );
        let npm = artifacts.binary.npm.as_deref().unwrap();
        for command in [artifacts.binary.install.as_str(), npm] {
            let args = cli_install_args(command);
            assert_eq!(
                args.license_key.as_deref(),
                Some(LICENSE_KEY_PLACEHOLDER),
                "{command}"
            );
            assert!(args.non_production, "{command}");
            assert!(!args.docker, "{command}");
            assert!(args.no_download_gateway, "{command}");
            assert_eq!(
                args.smtp_password.as_deref(),
                Some(SMTP_PASSWORD_PLACEHOLDER),
                "{command}"
            );
            assert_eq!(
                args.database_password.as_deref(),
                Some(DATABASE_PASSWORD_PLACEHOLDER),
                "{command}"
            );
        }
    }
}

/// An air-gapped server can't reach npm, and an upgrade installs the CLI itself.
#[test]
fn only_an_online_install_has_an_npm_command() {
    let build = |air_gapped, build: fn(&_, _, _) -> ServerInstallArtifacts| {
        let settings = ServerInstallSettings {
            air_gapped,
            ..settings()
        };
        let artifacts = build(&settings, DownloadSource::Scarf, None);
        let compose = artifacts.compose.unwrap();
        assert_eq!(compose.npm.is_some(), artifacts.binary.npm.is_some());
        compose.steps("the-key", CliSource::Npm).is_some()
    };
    let install = build_server_install_artifacts_with_license_server;
    assert!(build(false, install));
    assert!(!build(true, install));
    assert!(!build(false, build_server_upgrade_artifacts));
}

/// The settings the command writes, decoded from the base64 after `marker`.
fn written_settings(command: &str, marker: &str) -> SettingsFile {
    use base64ct::Encoding;
    let start = command.find(marker).expect("the command writes settings") + marker.len();
    let end = start + command[start..].find('\'').unwrap();
    let text = base64ct::Base64::decode_vec(&command[start..end]).unwrap();
    SettingsFile::parse(&String::from_utf8(text).unwrap())
}

fn pairs(file: &SettingsFile) -> Vec<(String, String)> {
    file.keys()
        .into_iter()
        .map(|key| (key.to_string(), file.get(key).unwrap().to_string()))
        .collect()
}

/// The settings a Linux command writes, as the server reads them.
fn linux_env(command: &str) -> Vec<(String, String)> {
    pairs(&written_settings(command, "XXXXXX\")\"\necho '"))
}

/// Loads an env file the way the running server does: through `ServerConfig::load`, reading
/// `SCANOPY_*` variables, with no flags. The counterpart of the daemon tests' clap round trip.
fn load_server_config(env: &[(String, String)]) -> ServerConfig {
    let mut loaded = None;
    figment::Jail::expect_with(|jail| {
        for (key, value) in env {
            jail.set_env(key, value);
        }
        loaded = Some(ServerConfig::load(ServerCli::default()).expect("the server loads"));
        Ok(())
    });
    loaded.unwrap()
}

/// Each chosen setting comes back from the server's real config loader, under both methods.
#[test]
fn the_server_loads_every_chosen_setting_from_the_env_file() {
    let settings = ServerInstallSettings {
        integrated_daemon: true,
        ..settings()
    };
    let artifacts = build_server_install_artifacts(&settings, DownloadSource::Scarf);
    for (method, daemon_url) in [
        (InstallMethod::Compose, COMPOSE_DAEMON_URL),
        (InstallMethod::Binary, NATIVE_DAEMON_URL),
    ] {
        let env: Vec<_> = linux_env(&artifacts.command(method).unwrap().install)
            .into_iter()
            .filter(|(key, _)| key != POSTGRES_PASSWORD_VAR)
            .collect();
        let config = load_server_config(&env);
        assert_eq!(config.license_key.as_deref(), Some(LICENSE_KEY_PLACEHOLDER));
        assert_eq!(config.public_url, "https://scanopy.example.com");
        assert!(config.public_url_configured, "{method:?}");
        assert!(config.use_secure_session_cookies);
        assert_eq!(config.smtp_relay.as_deref(), Some("smtp.example.com"));
        assert_eq!(config.smtp_port, Some(587));
        assert_eq!(config.smtp_username.as_deref(), Some("scanopy@example.com"));
        assert_eq!(
            config.smtp_password.as_deref(),
            Some(SMTP_PASSWORD_PLACEHOLDER)
        );
        assert_eq!(config.smtp_email.as_deref(), Some("alerts@example.com"));
        assert!(config.disable_registration);
        assert_eq!(
            config
                .server_admin_contact_email
                .as_ref()
                .map(|email| email.as_str()),
            Some("it@example.com")
        );
        assert_eq!(config.snapshot_retention_days_override, Some(14));
        assert!(config.disable_update_check);
        assert!(config.disable_download_gateway);
        assert_eq!(config.integrated_daemon_url.as_deref(), Some(daemon_url));
        assert!(config.non_production, "{method:?}");
    }
}

/// An air-gapped server skips release checks and the download gateway even when the request
/// leaves both unchecked.
#[test]
fn an_air_gapped_server_always_skips_release_checks() {
    let artifacts = build_server_install_artifacts(
        &ServerInstallSettings {
            air_gapped: true,
            ..ServerInstallSettings::default()
        },
        DownloadSource::Scarf,
    );
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        let env: Vec<_> = linux_env(&artifacts.command(method).unwrap().install)
            .into_iter()
            .filter(|(key, _)| key != POSTGRES_PASSWORD_VAR)
            .collect();
        let config = load_server_config(&env);
        assert!(config.disable_update_check, "{method:?}");
        // Daemon hosts with no internet use the bundle, so the gateway is the request's call.
        assert!(!config.disable_download_gateway, "{method:?}");
    }
}

/// The air-gapped download fetches the daemon bundle into the folder the server reads it from: next to the compose file, or copied to the
/// binary's working directory.
#[test]
fn an_air_gapped_server_gets_the_daemon_bundle() {
    let artifacts = build_server_install_artifacts(
        &ServerInstallSettings {
            air_gapped: true,
            ..settings()
        },
        DownloadSource::Scarf,
    );
    let compose = include_str!("../../../../../docker-compose.commercial.yml");
    assert!(compose.contains(&format!(
        "./{DAEMON_BUNDLE_FOLDER}:/app/{DAEMON_BUNDLE_FOLDER}"
    )));
    assert!(
        artifacts
            .binary
            .install
            .contains(&format!("sudo cp -r {DAEMON_BUNDLE_FOLDER} /opt/scanopy/"))
    );
}

/// With no features chosen the server keeps its defaults, including the localhost address,
/// and knows the address was never set.
#[test]
fn a_server_with_nothing_chosen_keeps_its_defaults() {
    let artifacts =
        build_server_install_artifacts(&ServerInstallSettings::default(), DownloadSource::Scarf);
    let env: Vec<_> = linux_env(&artifacts.compose.as_ref().unwrap().install)
        .into_iter()
        .filter(|(key, _)| key != POSTGRES_PASSWORD_VAR)
        .collect();
    let config = load_server_config(&env);
    let defaults = ServerConfig::default();
    assert_eq!(config.public_url, defaults.public_url);
    assert!(!config.public_url_configured);
    assert!(!config.use_secure_session_cookies);
    assert_eq!(config.smtp_relay, None);
    assert!(!config.disable_registration);
    assert!(!config.non_production);
}

/// The compose command's database password reaches the server only if the compose file reads
/// the variable the command writes, and the native one only through the database URL.
#[test]
fn the_database_password_reaches_the_server_on_both_methods() {
    let compose = include_str!("../../../../../docker-compose.commercial.yml");
    assert!(compose.contains(&format!("${{{POSTGRES_PASSWORD_VAR}:-")));
    let artifacts = build_server_install_artifacts(&settings(), DownloadSource::Scarf);
    let compose_env: HashMap<_, _> = linux_env(&artifacts.compose.as_ref().unwrap().install)
        .into_iter()
        .collect();
    let password = ServerInstallValues::placeholders().local_database_password;
    assert_eq!(compose_env[POSTGRES_PASSWORD_VAR], password);
    let binary_env: HashMap<_, _> = linux_env(&artifacts.binary.install).into_iter().collect();
    assert_eq!(
        binary_env[&InstallerSetting::DatabaseUrl.env_var()],
        native_database_url(&password)
    );
}

fn existing_database() -> ExternalDatabase {
    ExternalDatabase {
        host: "db.example.com".into(),
        port: None,
        name: "scanopy".into(),
        username: "scanopy_app".into(),
    }
}

/// On an existing database, both methods point the server at it and set up no PostgreSQL of
/// their own, online or air-gapped. The compose file turns its PostgreSQL off only if it reads
/// the variable the command writes, and takes the server's URL only if `.env` can set it.
#[test]
fn an_existing_database_replaces_the_local_one() {
    let compose_file = include_str!("../../../../../docker-compose.commercial.yml");
    assert!(compose_file.contains(&format!("replicas: ${{{POSTGRES_REPLICAS_VAR}:-1}}")));
    assert!(compose_file.contains("SCANOPY_DATABASE_URL: ${SCANOPY_DATABASE_URL:-"));
    let url = "postgresql://scanopy_app:<DATABASE_PASSWORD>@db.example.com:5432/scanopy";
    for air_gapped in [false, true] {
        let artifacts = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped,
                external_database: Some(existing_database()),
                ..settings()
            },
            DownloadSource::Scarf,
        );
        for method in [InstallMethod::Compose, InstallMethod::Binary] {
            let command = artifacts.command(method).unwrap();
            let env = linux_env(&command.install);
            assert!(env.iter().all(|(key, _)| key != POSTGRES_PASSWORD_VAR));
            let server_env: Vec<_> = env
                .iter()
                .filter(|(key, _)| key.starts_with("SCANOPY_"))
                .cloned()
                .collect();
            assert_eq!(
                load_server_config(&server_env).database_url,
                url,
                "{method:?} air_gapped={air_gapped}"
            );
            let text = all_text(command);
            for local in ["apt-get", "psql", "createdb", "postgresql/", "DB_PASSWORD"] {
                assert!(
                    !text.contains(local),
                    "{method:?} air_gapped={air_gapped}: {local}"
                );
            }
        }
        let compose_env: HashMap<_, _> = linux_env(&artifacts.compose.as_ref().unwrap().install)
            .into_iter()
            .collect();
        assert_eq!(compose_env[POSTGRES_REPLICAS_VAR], "0");
    }
}

#[test]
fn an_existing_database_takes_only_url_safe_parts() {
    for database in [
        ExternalDatabase {
            host: "db example".into(),
            ..existing_database()
        },
        ExternalDatabase {
            host: String::new(),
            ..existing_database()
        },
        ExternalDatabase {
            name: "scan/opy".into(),
            ..existing_database()
        },
        ExternalDatabase {
            username: "me@corp".into(),
            ..existing_database()
        },
    ] {
        let settings = ServerInstallSettings {
            external_database: Some(database.clone()),
            ..ServerInstallSettings::default()
        };
        assert!(settings.validate().is_err(), "{database:?}");
    }
    let settings = ServerInstallSettings {
        external_database: Some(existing_database()),
        ..ServerInstallSettings::default()
    };
    assert!(settings.validate().is_ok());
}

#[test]
fn email_settings_need_a_relay() {
    let no_relay = ServerInstallSettings {
        smtp_username: Some("user".into()),
        smtp_port: Some(587),
        ..Default::default()
    };
    let env = linux_env(
        &build_server_install_artifacts(&no_relay, DownloadSource::Scarf)
            .compose
            .unwrap()
            .install,
    );
    assert!(!env.iter().any(|(key, _)| key.starts_with("SCANOPY_SMTP_")));
}

/// An install on a host an earlier one left settings on, with `file` as they are now.
fn repeat(file: &SettingsFile) -> ServerInstallValues {
    ServerInstallValues {
        license_key: "new-key".into(),
        local_database_password: "generated".into(),
        earlier: Some(EarlierInstall {
            settings: file.clone(),
            stack: Some(ComposeStack::from_settings("/srv/scanopy".into(), file)),
            backup_suffix: "before".into(),
            ..Default::default()
        }),
        ..ServerInstallValues::placeholders()
    }
}

/// What an install writes, for one that writes the settings file.
struct Written {
    file: SettingsFile,
    backup_suffix: Option<String>,
    local_password: Option<LocalPassword>,
}

fn written_by(new: NewSettings) -> Written {
    match new.change {
        SettingsChange::Write {
            file,
            backup_suffix,
            local_password,
        } => Written {
            file,
            backup_suffix,
            local_password,
        },
        SettingsChange::Keep { differs } => panic!("the file stays, differs in {differs:?}"),
    }
}

/// The settings an install names, for one that leaves the settings file as it is.
fn differs_in(new: NewSettings) -> Vec<String> {
    match new.change {
        SettingsChange::Keep { differs } => differs,
        SettingsChange::Write { .. } => panic!("the install rewrites the file"),
    }
}

/// The file a first install by `method` writes.
fn first_file(settings: &ServerInstallSettings, method: InstallMethod) -> SettingsFile {
    let values = ServerInstallValues {
        license_key: "old-key".into(),
        local_database_password: "first".into(),
        ..ServerInstallValues::placeholders()
    };
    written_by(values.new_settings(settings, None, method)).file
}

/// An install on a file nobody edited, such as a repeat or a reinstall, writes the setup as it is now
/// and keeps the server's own database, down to the bytes of its line. Once a line is edited, or
/// without the hash, the file stays, and the settings the setup changed or turned off are named.
#[test]
fn an_install_writes_only_a_file_nobody_edited() {
    let url_key = InstallerSetting::DatabaseUrl.env_var();
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        let first = first_file(&settings(), method);
        assert!(first.unedited());
        let changed = ServerInstallSettings {
            disable_registration: false,
            ..settings()
        };
        let new = written_by(repeat(&first).new_settings(&changed, None, method));
        let file = new.file;
        assert!(file.unedited());
        assert_eq!(file.get("SCANOPY_LICENSE_KEY"), Some("new-key"));
        assert_eq!(file.get("SCANOPY_DISABLE_REGISTRATION"), None);
        for key in [POSTGRES_PASSWORD_VAR, &url_key] {
            assert_eq!(file.line(key), first.line(key));
        }
        assert_eq!(
            new.local_password.is_some_and(|local| local.kept),
            method == InstallMethod::Binary
        );
        // The content changes, so the old file is saved. The same content again changes nothing.
        assert_eq!(new.backup_suffix.as_deref(), Some("before"));
        let again = written_by(repeat(&file).new_settings(&changed, None, method));
        assert_eq!(again.file, file);
        assert_eq!(again.backup_suffix, None);

        let added = format!("{}SCANOPY_METRICS_TOKEN=t\n", first.text());
        let no_hash = first.text().lines().skip(1).collect::<Vec<_>>().join("\n");
        for edited in [added, no_hash] {
            let edited = SettingsFile::parse(&edited);
            let new = repeat(&edited).new_settings(&changed, None, method);
            assert_eq!(
                differs_in(new),
                ["SCANOPY_LICENSE_KEY", "SCANOPY_DISABLE_REGISTRATION"],
                "{method:?}"
            );
        }
    }
    // An editor that saves Windows line endings changes nothing the server reads.
    let first = first_file(&settings(), InstallMethod::Binary);
    assert!(SettingsFile::parse(&first.text().replace('\n', "\r\n")).unedited());
}

/// An existing database takes the command's password as typed, on the first install and on a repeat
/// that corrects it. One that looks like the install's own, on this host and called scanopy, is
/// still the user's.
#[test]
fn an_existing_database_takes_the_commands_password() {
    let url_key = InstallerSetting::DatabaseUrl.env_var();
    let on_this_host = ServerInstallSettings {
        external_database: Some(ExternalDatabase {
            host: "localhost".into(),
            port: None,
            name: "scanopy".into(),
            username: "scanopy".into(),
        }),
        ..settings()
    };
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        let mut file = SettingsFile::default();
        for password in ["wrong", r"a$b/c%40d@e'f"] {
            let values = ServerInstallValues {
                database_password: Some(password.into()),
                ..repeat(&file)
            };
            assert!(!values.moves_database(&on_this_host, method));
            let new = written_by(values.new_settings(&on_this_host, None, method));
            assert_eq!(new.local_password, None);
            file = new.file;
            let url = url::Url::parse(file.get(&url_key).unwrap()).unwrap();
            let read = urlencoding::decode(url.password().unwrap()).unwrap();
            assert_eq!(read, password);
            assert!(file.note(CREATED_DATABASE).is_none());
        }
    }
}

/// A server never moves between its own database and an existing one, installed or not, which would
/// leave its data behind. A file the user edited isn't rewritten, so it can't move.
#[test]
fn an_install_that_would_change_databases_is_caught() {
    let on_external = ServerInstallSettings {
        external_database: Some(existing_database()),
        ..settings()
    };
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        for (had, wants) in [(&settings(), &on_external), (&on_external, &settings())] {
            let file = first_file(had, method);
            assert!(repeat(&file).moves_database(wants, method));
            assert!(!repeat(&file).moves_database(had, method));
            let edited = SettingsFile::parse(&format!("{}A=1\n", file.text()));
            assert!(!repeat(&edited).moves_database(wants, method));
            let new = repeat(&edited).new_settings(wants, None, method);
            let url_key = InstallerSetting::DatabaseUrl.env_var();
            assert!(differs_in(new).contains(&url_key), "{method:?}");
        }
    }
}

/// The server refuses a setting given both ways, so one the compose file reads from a secret isn't
/// written.
#[test]
fn a_setting_the_compose_file_reads_from_a_secret_is_not_written() {
    let url_key = InstallerSetting::DatabaseUrl.env_var();
    let mut values = repeat(&SettingsFile::default());
    values.earlier.as_mut().unwrap().read_from_files =
        vec!["SCANOPY_LICENSE_KEY".into(), url_key.clone()];
    let new = values.new_settings(&settings(), None, InstallMethod::Compose);
    assert_eq!(new.from_files, ["SCANOPY_LICENSE_KEY"]);
    let file = written_by(new).file;
    assert_eq!(file.get("SCANOPY_LICENSE_KEY"), None);
    assert_eq!(file.get(&url_key), None);
}

/// A stack started under another name or with override files starts the same way again, and the
/// settings file remembers both once Docker has forgotten them.
#[test]
fn a_custom_compose_stack_starts_the_same_way_again() {
    let stack = ComposeStack {
        folder: "/srv/scanopy".into(),
        project: "mine".into(),
        files: vec![COMPOSE_FILE.into(), "override.yml".into()],
    };
    let file = SettingsFile::write(&stack.to_settings(&SettingsFile::default()), &[]);
    let read_back = ComposeStack::from_settings("/srv/scanopy".into(), &file);
    assert_eq!(read_back, stack);
    assert!(read_back.to_settings(&file).is_empty());
    // An uninstall adds the same lines, and the file still counts as the install's own.
    let first = first_file(&settings(), InstallMethod::Compose);
    let kept = first.with(&stack.to_settings(&first));
    assert!(kept.unedited());
    assert_eq!(
        ComposeStack::from_settings("/srv/scanopy".into(), &kept),
        stack
    );
    let command = read_back.command();
    for part in ["mine".to_string()].into_iter().chain(
        stack
            .paths()
            .map(|file| file.to_string_lossy().into_owned()),
    ) {
        assert!(command.contains(&quote_bash(&part)), "{command}");
        assert!(read_back.args().contains(&part));
    }
    // Containers that name no file leave the one the settings have.
    let unknown = ComposeStack::from_docker("mine", &[]);
    assert!(unknown.to_settings(&file).is_empty());
}

/// Values reach the server as typed. `dotenvy` is what the Windows service reads the file with, and
/// follows the same quoting rules as Docker Compose and systemd for the forms an install writes.
#[test]
fn a_written_value_is_read_back_as_typed() {
    let values = [
        "plain",
        "#starts",
        "a#b",
        "a #b",
        r"abc\",
        r"C:\new\table",
        "it's",
        r"it's $HOME \ `id` #4",
        r#"$x`y\z" #"#,
        r#"[{"name":"Okta","secret":"a$b"}]"#,
        "${HOME}",
        " spaces ",
        "two\nlines",
    ];
    let settings: Vec<_> = values
        .iter()
        .enumerate()
        .map(|(n, value)| (format!("V{n}"), value.to_string()))
        .collect();
    let file = SettingsFile::write(&settings, &[]);
    let read: Vec<_> = dotenvy::from_read_iter(file.text().as_bytes())
        .map(Result::unwrap)
        .collect();
    assert_eq!(read, settings);
    assert_eq!(pairs(&file), settings);
}

/// Docker Compose uses the last of two lines for one key and the Windows service the first, and an
/// editor's byte-order mark isn't part of the first key.
#[test]
fn an_edited_file_is_read_as_the_server_reads_it() {
    let file = SettingsFile::parse(
        "\u{feff}P=one\nexport P='two'\nQ=x # note\nR=\"a\nb=c\"\nS='open\nT=1\n",
    );
    let read = if cfg!(windows) { "one" } else { "two" };
    assert_eq!(file.get("P"), Some(read));
    assert_eq!(file.get("Q"), Some("x"));
    assert_eq!(file.get("R"), Some("a\nb=c"));
    assert_eq!(file.get("b"), None);
    assert_eq!(file.get("T"), Some("1"));
}

/// The server side of an air-gapped install reaches no network, and finds the files the
/// download step put in the directory.
#[test]
fn an_air_gapped_install_downloads_first_and_installs_offline() {
    let artifacts = build_server_install_artifacts(
        &ServerInstallSettings {
            air_gapped: true,
            ..settings()
        },
        DownloadSource::Scarf,
    );
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        let command = artifacts.command(method).unwrap();
        let install = &command.install;
        // An offline host may lack curl and can't install it, so not even the wait uses it.
        for network in [
            "curl",
            "apt-get update",
            "apt-get install -y postgresql",
            "docker compose -f docker-compose.commercial.yml pull",
        ] {
            assert!(
                !install.contains(network),
                "{method:?} install runs {network}"
            );
        }
    }
    let compose = artifacts.compose.as_ref().unwrap();
    assert!(
        compose
            .install
            .contains("docker load -i \"scanopy-compose-images-$ARCH.tar\"")
    );
    assert!(compose.install.contains("--pull never"));
    let binary = &artifacts.binary;
    // apt reads only the archive the download saved, never the host's own sources.
    assert!(
        binary
            .install
            .contains("-o Dir::Etc::SourceParts=/dev/null")
    );
    assert!(binary.install.starts_with("set -e\n"));
}

/// A dev or staging Cloud's keys check in with it: the online command tells the server where,
/// and the air-gapped one, which never checks in, doesn't.
#[test]
fn a_non_production_cloud_points_online_servers_at_itself() {
    let url = "http://192.168.65.254:60072";
    let online = build_server_install_artifacts_with_license_server(
        &settings(),
        DownloadSource::Scarf,
        Some(url),
    );
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        let args = cli_install_args(&online.command(method).unwrap().install);
        assert_eq!(args.license_server_url.as_deref(), Some(url), "{method:?}");
        assert_eq!(args.docker, method == InstallMethod::Compose, "{method:?}");
    }
    let air_gapped = build_server_install_artifacts_with_license_server(
        &ServerInstallSettings {
            air_gapped: true,
            ..settings()
        },
        DownloadSource::Scarf,
        Some(url),
    );
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        assert!(
            !air_gapped.command(method).unwrap().install.contains(url),
            "{method:?}"
        );
    }
}

/// The integrated daemon runs only when chosen: the compose profile and the daemon download
/// appear, and the server is told where to reach it, on both methods and both deployments.
#[test]
fn the_integrated_daemon_is_opt_in() {
    for air_gapped in [false, true] {
        let off = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped,
                ..settings()
            },
            DownloadSource::Scarf,
        );
        let on = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped,
                integrated_daemon: true,
                ..settings()
            },
            DownloadSource::Scarf,
        );
        for method in [InstallMethod::Compose, InstallMethod::Binary] {
            let off_text = all_text(off.command(method).unwrap());
            let on_text = all_text(on.command(method).unwrap());
            assert!(
                !off_text.contains("SCANOPY_INTEGRATED_DAEMON_URL"),
                "{method:?}"
            );
            assert!(!off_text.contains("integrated-daemon"), "{method:?}");
            assert!(!off_text.contains("scanopy-daemon"), "{method:?}");
            assert!(
                on_text.contains("SCANOPY_INTEGRATED_DAEMON_URL"),
                "{method:?}"
            );
        }
        let compose = all_text(on.compose.as_ref().unwrap());
        assert!(compose.contains(DAEMON_PROFILE));
        assert!(compose.contains(COMPOSE_DAEMON_URL));
        let binary = all_text(&on.binary);
        assert!(binary.contains(NATIVE_DAEMON_URL));
        assert!(binary.contains(&format!(" install {NATIVE_DAEMON_INSTALL}")));
    }
}

/// Both steps and the settings they write.
fn all_text(command: &ServerInstallCommand) -> String {
    let marker = if command.install.starts_with("& {") {
        "FromBase64String('"
    } else {
        "XXXXXX\")\"\necho '"
    };
    format!(
        "{}\n{}\n{}",
        command.prepare.as_deref().unwrap_or(""),
        command.install,
        written_settings(&command.install, marker).text()
    )
}

/// The release job collects PostgreSQL's packages in the server's architecture, from the mirror that
/// serves it, by a container in its own architecture.
#[test]
fn postgresqls_packages_come_from_the_mirror_for_their_architecture() {
    let packages = postgresql_packages_script(ServerDistro::Ubuntu2404, ServerArch::Arm64, "/out");
    assert!(packages.contains("-o APT::Architecture=arm64"));
    assert!(packages.contains("deb http://ports.ubuntu.com/ubuntu-ports noble main"));
    assert!(packages.contains("--platform \"linux/$(docker info"));
    assert!(packages.contains("ubuntu:24.04"));
}

/// Runs the start of the offline install script as a host would, up to its first change, and
/// returns the PostgreSQL archive it picks for the host's `/etc/os-release`.
#[cfg(unix)]
#[test]
fn the_offline_script_names_the_archive_the_download_fetched() {
    use strum::IntoEnumIterator;
    for (distro, id, version) in [
        (ServerDistro::Debian12, "debian", "12"),
        (ServerDistro::Debian13, "debian", "13"),
        (ServerDistro::Ubuntu2204, "ubuntu", "22.04"),
        (ServerDistro::Ubuntu2404, "ubuntu", "24.04"),
    ] {
        assert_eq!(
            ServerDistro::from_os_release(&format!("{id} {version}")),
            Some(distro)
        );
        for arch in ServerArch::iter() {
            let install = render_server_install(
                &ServerInstallSettings {
                    air_gapped: true,
                    ..settings()
                },
                DownloadSource::Scarf,
                None,
                &ServerInstallValues::placeholders(),
            )
            .binary
            .install;
            let line = install
                .lines()
                .find(|line| line.starts_with("POSTGRESQL="))
                .unwrap();
            let script = format!(
                "ID={id}; VERSION_ID={version}; ARCH={}; {line}; echo \"$POSTGRESQL\"",
                arch.slug()
            );
            let out = std::process::Command::new("bash")
                .args(["-c", &script])
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).trim(),
                distro.postgresql_asset(arch)
            );
        }
    }
    assert_eq!(ServerDistro::from_os_release("debian 11"), None);
}

/// A setup saved before the download covered every architecture and release still loads.
#[test]
fn a_setup_saved_with_an_architecture_and_release_still_loads() {
    let mut saved = serde_json::to_value(settings()).unwrap();
    for (field, value) in [("arch", "arm64"), ("distro", "other")] {
        saved[field] = value.into();
    }
    let loaded: ServerInstallSettings = serde_json::from_value(saved).unwrap();
    assert_eq!(loaded, settings());
}

#[test]
fn an_online_install_is_one_command() {
    let artifacts = build_server_install_artifacts(&settings(), DownloadSource::Scarf);
    assert!(artifacts.compose.as_ref().unwrap().prepare.is_none());
    assert!(artifacts.binary.prepare.is_none());
}

#[test]
fn values_that_would_expand_in_the_heredoc_are_refused() {
    for bad in [
        "http://x/$(id)",
        "http://x/`id`",
        "http://x/\nEOF",
        "not a url",
    ] {
        let settings = ServerInstallSettings {
            public_url: Some(bad.into()),
            ..Default::default()
        };
        assert!(settings.validate().is_err(), "{bad:?} was accepted");
    }
    let mut smtp = settings();
    smtp.smtp_username = Some("user$HOME".into());
    assert!(smtp.validate().is_err());
    let mut contact = settings();
    contact.server_admin_contact_email = Some("it@example.com`id`".into());
    assert!(contact.validate().is_err());
    assert!(settings().validate().is_ok());
    assert!(ServerInstallSettings::default().validate().is_ok());
}

fn windows(settings: ServerInstallSettings) -> ServerInstallSettings {
    ServerInstallSettings {
        os: ServerOs::Windows,
        ..settings
    }
}

/// The settings a Windows command writes, as the server reads them.
fn windows_env(command: &str) -> Vec<(String, String)> {
    pairs(&written_settings(command, "FromBase64String('"))
}

/// The arguments of the line that runs `exe`, split as the program receives them.
fn invocation(command: &str, exe: &str) -> Vec<String> {
    let line = command
        .lines()
        .find(|line| line.starts_with(&format!(".\\{exe} ")))
        .unwrap_or_else(|| panic!("no line runs {exe}"));
    crate::server::launch::tests::split_windows_command_line(line)
}

/// Each chosen setting comes back from the server's real config loader, online and air-gapped,
/// and the local database URL carries the password the command generates.
#[test]
fn a_windows_server_loads_every_chosen_setting_from_the_env_file() {
    for air_gapped in [false, true] {
        let artifacts = build_server_install_artifacts(
            &windows(ServerInstallSettings {
                air_gapped,
                integrated_daemon: true,
                ..settings()
            }),
            DownloadSource::Scarf,
        );
        let config = load_server_config(&windows_env(&artifacts.binary.install));
        assert_eq!(config.license_key.as_deref(), Some(LICENSE_KEY_PLACEHOLDER));
        assert_eq!(config.public_url, "https://scanopy.example.com");
        assert!(config.use_secure_session_cookies);
        assert_eq!(config.smtp_relay.as_deref(), Some("smtp.example.com"));
        assert_eq!(config.smtp_port, Some(587));
        assert_eq!(
            config.smtp_password.as_deref(),
            Some(SMTP_PASSWORD_PLACEHOLDER)
        );
        assert!(config.disable_registration);
        assert_eq!(config.snapshot_retention_days_override, Some(14));
        assert!(config.disable_update_check);
        assert!(config.disable_download_gateway);
        assert!(config.non_production);
        assert_eq!(
            config.integrated_daemon_url.as_deref(),
            Some(NATIVE_DAEMON_URL)
        );
        assert_eq!(
            config.database_url,
            native_database_url(&ServerInstallValues::placeholders().local_database_password)
        );
    }
}

/// The server's `install` line parses back through the server's own command line, pointing the
/// service at the env file the command writes and starting it after the local PostgreSQL. The
/// daemon's parses back through the daemon's, with the address and port the server dials.
#[test]
fn the_windows_install_lines_parse_back() {
    use crate::daemon::shared::config::{DaemonCli, DaemonCommand};
    use crate::server::launch::{ServerCommand, ServerLaunch};
    use clap::Parser;

    for (external_database, depends_on) in [
        (None, Some(windows::POSTGRES_SERVICE)),
        (Some(existing_database()), None),
    ] {
        let artifacts = build_server_install_artifacts(
            &windows(ServerInstallSettings {
                integrated_daemon: true,
                external_database,
                ..settings()
            }),
            DownloadSource::Scarf,
        );
        let install = &artifacts.binary.install;
        let launch =
            ServerLaunch::try_parse_from(invocation(install, windows::SERVER_EXE)).unwrap();
        let Some(ServerCommand::Install(args)) = launch.command else {
            panic!("the line runs install");
        };
        assert_eq!(args.env_file.to_str(), Some(windows::WINDOWS_ENV_FILE));
        assert_eq!(args.depends_on.as_deref(), depends_on);
        // The new file takes the name the service reads.
        assert!(install.contains(&format!(
            "Move-Item \"{0}.new\" \"{0}\"",
            windows::WINDOWS_ENV_FILE
        )));

        let daemon_exe = DaemonBundleFile::WindowsExe.to_string();
        let cli = DaemonCli::try_parse_from(invocation(install, &daemon_exe)).unwrap();
        let Some(DaemonCommand::Install(daemon)) = cli.command else {
            panic!("the line runs install");
        };
        assert_eq!(
            daemon.args.server_url.as_deref(),
            Some("http://127.0.0.1:60072")
        );
        assert_eq!(daemon.args.daemon_port, Some(60073));
    }
}

/// The Windows server step reaches no network: it runs the copied installers and copies the
/// daemon bundle into the server's folder. The download step creates the file the install checks
/// for, and fetches each installer the install runs.
#[test]
fn an_air_gapped_windows_install_downloads_first_and_installs_offline() {
    let artifacts = build_server_install_artifacts(
        &windows(ServerInstallSettings {
            air_gapped: true,
            integrated_daemon: true,
            ..settings()
        }),
        DownloadSource::Scarf,
    );
    let command = &artifacts.binary;
    let prepare = command.prepare.as_deref().unwrap();
    for line in command.install.lines() {
        if line.contains("Invoke-WebRequest") {
            assert!(line.contains("http://127.0.0.1:60072/"), "{line}");
        }
        for network in ["github.com", "get.scanopy.net", "enterprisedb", "docker "] {
            assert!(!line.contains(network), "{line}");
        }
    }
    assert!(command.install.contains(&format!(
        "if (Test-Path {DAEMON_BUNDLE_FOLDER}) {{ Copy-Item -Recurse {DAEMON_BUNDLE_FOLDER} \"$env:ProgramData\\Scanopy\\{DAEMON_BUNDLE_FOLDER}\" }}"
    )));
    assert!(
        command
            .install
            .contains(&format!("if (-not (Test-Path .\\{}))", windows::SERVER_EXE))
    );
    for file in [
        windows::SERVER_EXE.to_string(),
        "postgresql-installer.exe".to_string(),
        DaemonBundleFile::WindowsExe.to_string(),
    ] {
        assert!(
            prepare.contains(&format!("-OutFile \"{file}\""))
                || prepare.contains(&format!("-OutFile {file}")),
            "{file}"
        );
        assert!(command.install.contains(&format!(".\\{file}")), "{file}");
    }
    assert!(prepare.contains(windows::POSTGRES_INSTALLER_URL));
    assert!(prepare.contains(&format!("-OutFile \"{}\"", windows::CLI_EXE)));
    // The license URL and release check are off, as on Linux.
    let config = load_server_config(&windows_env(&command.install));
    assert!(config.disable_update_check);
}

/// On an existing database the command installs no PostgreSQL and makes no password, and the
/// service starts with no dependency.
#[test]
fn a_windows_server_on_an_existing_database_installs_no_postgresql() {
    for air_gapped in [false, true] {
        let command = build_server_install_artifacts(
            &windows(ServerInstallSettings {
                air_gapped,
                external_database: Some(existing_database()),
                ..settings()
            }),
            DownloadSource::Scarf,
        )
        .binary;
        let text = all_text(&command);
        for local in ["postgresql-installer", "psql", "DbPassword", "--depends-on"] {
            assert!(!text.contains(local), "air_gapped={air_gapped}: {local}");
        }
        assert_eq!(
            load_server_config(&windows_env(&command.install)).database_url,
            "postgresql://scanopy_app:<DATABASE_PASSWORD>@db.example.com:5432/scanopy"
        );
    }
}

/// Windows offers no Compose install.
#[test]
fn windows_offers_the_binary_only() {
    let artifacts = build_server_install_artifacts(&windows(settings()), DownloadSource::Scarf);
    assert!(artifacts.command(InstallMethod::Compose).is_none());
    assert!(windows(settings()).validate().is_ok());
}

/// Each Windows step is one script block, so a console that runs a paste line by line still runs
/// it whole and stops at the first failure. A blank line would end the block early.
#[test]
fn every_windows_step_runs_as_one_script_block() {
    for air_gapped in [false, true] {
        for integrated_daemon in [false, true] {
            let command = build_server_install_artifacts(
                &windows(ServerInstallSettings {
                    air_gapped,
                    integrated_daemon,
                    ..settings()
                }),
                DownloadSource::Scarf,
            )
            .binary;
            for step in command.prepare.iter().chain([&command.install]) {
                let lines: Vec<_> = step.lines().collect();
                assert_eq!(lines.first(), Some(&"& {"));
                assert_eq!(lines.last(), Some(&"}"));
                assert!(lines.iter().all(|line| !line.trim().is_empty()), "{step}");
                assert!(step.contains("$ErrorActionPreference = 'Stop'"));
                assert_eq!(
                    step.matches('{').count(),
                    step.matches('}').count(),
                    "{step}"
                );
                assert!(
                    !step.lines().any(
                        |line| line.trim_start().starts_with("exit") || line.contains("; exit")
                    ),
                    "exit would close the console"
                );
            }
            let text = all_text(&command);
            assert_eq!(
                text.contains("scanopy-daemon"),
                integrated_daemon,
                "air_gapped={air_gapped}"
            );
        }
    }
}

/// A step that fails stops the script, and whatever runs the wrapped script sees the failure, so
/// the installer reports it instead of waiting on a server nothing started.
#[cfg(unix)]
#[test]
fn a_failed_step_ends_the_wrapped_script_with_its_status() {
    let run = |script: &str| {
        std::process::Command::new("bash")
            .args(["-c", &in_bash(script)])
            .output()
            .unwrap()
    };
    let failed = run("echo first\nfalse\necho after");
    assert!(!failed.status.success());
    let out = String::from_utf8_lossy(&failed.stdout);
    assert!(out.contains("first") && !out.contains("after"), "{out}");

    assert!(run("echo done").status.success());
}

/// The script file can hold a key, so none stays in the temp folder after Ctrl-C or a closed
/// terminal.
#[cfg(unix)]
#[test]
fn an_interrupted_wrapped_script_leaves_no_file() {
    use std::os::unix::process::CommandExt;
    for signal in ["INT", "TERM", "HUP"] {
        let temp = tempfile::tempdir().unwrap();
        let ready = temp.path().join("ready");
        let script = format!("touch '{}'\nsleep 5", ready.display());
        let mut child = std::process::Command::new("bash")
            .args(["-c", &in_bash(&script)])
            .env("TMPDIR", temp.path())
            .process_group(0)
            .spawn()
            .unwrap();
        while !ready.exists() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::process::Command::new("kill")
            .args([
                format!("-{signal}"),
                "--".into(),
                format!("-{}", child.id()),
            ])
            .status()
            .unwrap();
        assert!(!child.wait().unwrap().success());
        // The signal ends the outer shell too, which can exit before the subshell has cleaned up.
        let left = || std::fs::read_dir(temp.path()).unwrap().count();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while left() > 1 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(left(), 1, "{signal}: only the ready file stays");
    }
}

/// On a new host nothing has made the folder yet. On Windows the settings also come before
/// PostgreSQL, whose password only they keep, so an install that stops there can be repeated.
#[test]
fn the_settings_go_into_a_folder_the_script_made_before_postgresql() {
    let folders = [
        (
            ServerOs::Linux,
            "sudo mkdir -p /opt/scanopy /etc/scanopy",
            "NEW_SETTINGS=",
        ),
        (
            ServerOs::Windows,
            r#"New-Item -ItemType Directory -Force "$env:ProgramData\Scanopy""#,
            r#"New-Item -ItemType File "$env:ProgramData\Scanopy\server.env.new""#,
        ),
    ];
    for (os, make_folder, write_file) in folders {
        for air_gapped in [false, true] {
            let chosen = ServerInstallSettings {
                os,
                air_gapped,
                ..settings()
            };
            let script = render_server_install(
                &chosen,
                DownloadSource::Scarf,
                None,
                &ServerInstallValues::placeholders(),
            )
            .command(InstallMethod::Binary)
            .unwrap()
            .install
            .clone();
            let at = |text: &str| {
                script
                    .find(text)
                    .unwrap_or_else(|| panic!("{os:?} air_gapped={air_gapped}: no {text}"))
            };
            assert!(
                at(make_folder) < at(write_file),
                "{os:?} air_gapped={air_gapped}"
            );
            if os == ServerOs::Windows {
                assert!(
                    at(write_file) < at("Install PostgreSQL 17"),
                    "air_gapped={air_gapped}"
                );
            }
        }
    }
}

/// The integrated daemon waits for its server to answer, so every script that installs one
/// starts the server and waits for it first.
#[test]
fn the_integrated_daemon_installs_after_the_server_answers() {
    for os in [ServerOs::Linux, ServerOs::Windows] {
        for air_gapped in [false, true] {
            let chosen = ServerInstallSettings {
                os,
                air_gapped,
                integrated_daemon: true,
                ..settings()
            };
            let script = render_server_install(
                &chosen,
                DownloadSource::Scarf,
                None,
                &ServerInstallValues::placeholders(),
            )
            .command(InstallMethod::Binary)
            .unwrap()
            .install
            .clone();
            let wait = script
                .find("Wait up to 3 minutes for the server to start")
                .unwrap_or_else(|| panic!("{os:?} air_gapped={air_gapped}: no server wait"));
            let daemon = script
                .find("daemon, which scans this host")
                .or_else(|| script.find("daemon that scans this host"))
                .unwrap_or_else(|| panic!("{os:?} air_gapped={air_gapped}: no daemon step"));
            assert!(
                wait < daemon,
                "{os:?} air_gapped={air_gapped}: the daemon installs before the server answers"
            );
        }
    }
}

/// A note on what a script supports reads as a comment, not a step the script announces.
#[test]
fn platform_notes_are_not_announced_as_steps() {
    for external in [false, true] {
        let chosen = ServerInstallSettings {
            external_database: external.then(|| ExternalDatabase {
                host: "db.example.com".into(),
                port: None,
                name: "scanopy".into(),
                username: "scanopy".into(),
            }),
            ..settings()
        };
        let script = render_server_install(
            &chosen,
            DownloadSource::Scarf,
            None,
            &ServerInstallValues::placeholders(),
        )
        .command(InstallMethod::Binary)
        .unwrap()
        .install
        .clone();
        let announced: Vec<_> = script
            .lines()
            .filter(|line| line.starts_with(&format!("echo '{STEP_PREFIX}")))
            .collect();
        assert!(
            announced
                .iter()
                .all(|line| !line.contains("Other distributions") && !line.contains("Any Linux")),
            "{announced:?}"
        );
        assert!(
            announced
                .iter()
                .any(|line| line.contains("Create the scanopy user and folders"))
        );
    }
}

/// `scanopy server install` names the failure by the step a script stopped in, so it has to know
/// every step a script announces.
#[test]
fn every_announced_step_is_known() {
    let marks = [
        (format!("echo '{STEP_PREFIX}"), r"'\''"),
        (format!("Write-Host '{STEP_PREFIX}"), "''"),
    ];
    for os in [ServerOs::Linux, ServerOs::Windows] {
        for air_gapped in [false, true] {
            for external_database in [None, Some(existing_database())] {
                let settings = ServerInstallSettings {
                    os,
                    air_gapped,
                    external_database,
                    integrated_daemon: true,
                    ..settings()
                };
                for method in [InstallMethod::Compose, InstallMethod::Binary] {
                    let earlier = first_file(&settings, method);
                    for values in [ServerInstallValues::placeholders(), repeat(&earlier)] {
                        let rendered =
                            render_server_install(&settings, DownloadSource::Scarf, None, &values);
                        let Some(command) = rendered.command(method) else {
                            continue;
                        };
                        let mut announced = 0;
                        for line in command.install.lines() {
                            for (mark, quote) in &marks {
                                let Some(step) = line.trim_start().strip_prefix(mark.as_str())
                                else {
                                    continue;
                                };
                                let step = step.trim_end_matches('\'').replace(quote, "'");
                                assert!(ScriptStep::announced(&step).is_some(), "{step}");
                                announced += 1;
                            }
                        }
                        assert!(announced > 0, "{os:?} {method:?}");
                    }
                }
            }
        }
    }
}

/// A server install lists Docker Compose exactly where it runs Docker, so the setup shows it as a
/// step before a command that needs it. No download needs Docker: every file it saves comes from
/// the release.
#[test]
fn only_a_compose_install_needs_docker() {
    let calls_docker = |script: &str| {
        script
            .lines()
            .any(|line| line.split_whitespace().any(|word| word == "docker"))
    };
    for os in [ServerOs::Linux, ServerOs::Windows] {
        for air_gapped in [false, true] {
            for external_database in [None, Some(existing_database())] {
                for integrated_daemon in [false, true] {
                    let settings = ServerInstallSettings {
                        os,
                        air_gapped,
                        external_database: external_database.clone(),
                        integrated_daemon,
                        ..settings()
                    };
                    let scripts = render_server_install(
                        &settings,
                        DownloadSource::Scarf,
                        None,
                        &ServerInstallValues::placeholders(),
                    );
                    for method in [InstallMethod::Compose, InstallMethod::Binary] {
                        let Some(command) = scripts.command(method) else {
                            continue;
                        };
                        let download = command.prepare.clone().unwrap_or_default();
                        let case = format!("{os:?} air_gapped={air_gapped} {method:?}");
                        // Every file a download saves comes from the release, so the
                        // download machine needs no Docker.
                        assert!(!calls_docker(&download), "download, {case}");
                        assert_eq!(
                            command
                                .install_requires
                                .iter()
                                .any(|r| r.prerequisite == InstallPrerequisite::DockerCompose),
                            calls_docker(&command.install),
                            "install, {case}"
                        );
                    }
                }
            }
        }
    }
}

/// The setup asks for PostgreSQL on exactly the installs whose script stops without it: an upgrade
/// finds it installed, and every other install brings it or uses the user's own database.
#[test]
fn only_an_install_that_can_stop_for_postgresql_asks_for_it_first() {
    for os in [ServerOs::Linux, ServerOs::Windows] {
        for air_gapped in [false, true] {
            for external_database in [None, Some(existing_database())] {
                let case = format!(
                    "{os:?} air_gapped={air_gapped} own_database={}",
                    external_database.is_some()
                );
                let settings = ServerInstallSettings {
                    os,
                    air_gapped,
                    external_database,
                    ..settings()
                };
                let scripts = render_server_install(
                    &settings,
                    DownloadSource::Scarf,
                    None,
                    &ServerInstallValues::placeholders(),
                );
                for method in [InstallMethod::Compose, InstallMethod::Binary] {
                    let Some(command) = scripts.command(method) else {
                        continue;
                    };
                    assert_eq!(
                        command
                            .install_requires
                            .iter()
                            .any(|r| r.prerequisite == InstallPrerequisite::Postgresql),
                        command
                            .install
                            .contains("Install PostgreSQL from your distribution"),
                        "{case} {method:?}"
                    );
                }
            }
        }
    }
}

/// The copied folder decides an air-gapped install: the command the setup shows parses back into
/// an install with no key and no `--docker`, which the CLI reads from the folder it runs from: the
/// key file, and the images archive a Compose download saves.
#[test]
fn an_air_gapped_install_command_leaves_the_key_and_method_to_the_folder() {
    let artifacts = build_server_install_artifacts_with_license_server(
        &ServerInstallSettings {
            air_gapped: true,
            ..settings()
        },
        DownloadSource::Scarf,
        None,
    );
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        let args = cli_install_args(&artifacts.command(method).unwrap().install);
        assert_eq!(args.license_key, None, "{method:?}");
        assert!(!args.docker, "{method:?}");
    }
}

/// The email holds the steps the setup shows, in its order: each prerequisite with its reason,
/// the download, the delete line and the install, with the key in every command that names it.
#[test]
fn the_emailed_steps_follow_the_setups_steps_in_order() {
    use crate::server::email::messages::Email;
    use crate::server::email::messages::html_escape;
    use crate::server::email::messages::install_command::{InstallCommand, InstallTarget};
    use crate::server::shared::types::metadata::TypeMetadataProvider;

    // The npm package sets the Node.js version it needs. The email and the setup windows name it.
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let read = |file: &str| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(repo.join(file)).unwrap()).unwrap()
    };
    let package = read("npm/cli/package.json");
    let node = package["engines"]["node"].as_str().unwrap();
    let needs_node = format!("Node.js {} or later", node.trim_start_matches(">="));
    let messages = read("messages/en.json");
    let shown = messages["installCli_needsNode"].as_str().unwrap();
    assert!(shown.contains(&needs_node), "{shown}");

    for os in [ServerOs::Linux, ServerOs::Windows] {
        for air_gapped in [false, true] {
            let settings = ServerInstallSettings {
                os,
                air_gapped,
                ..settings()
            };
            let artifacts = build_server_install_artifacts_with_license_server(
                &settings,
                DownloadSource::Scarf,
                None,
            );
            for method in [InstallMethod::Compose, InstallMethod::Binary] {
                let Some(command) = artifacts.command(method) else {
                    continue;
                };
                for cli in [CliSource::Script, CliSource::Npm] {
                    let case = format!("{os:?} air_gapped={air_gapped} {method:?} {cli:?}");
                    let Some(steps) = command.steps("the-key", cli) else {
                        assert!(air_gapped, "{case}: no steps");
                        continue;
                    };
                    let html = InstallCommand {
                        steps: steps.clone(),
                        target: InstallTarget::Server { method, os },
                    }
                    .body_html();

                    let expected: Vec<String> = command
                        .install_requires
                        .iter()
                        .map(|r| r.purpose.description().to_string())
                        .chain(steps.download.clone())
                        .chain(steps.remove_download.clone())
                        .chain([steps.install.clone()])
                        .map(|text| html_escape(&text))
                        .collect();
                    let mut from = 0;
                    for step in &expected {
                        let at = html[from..]
                            .find(step.as_str())
                            .unwrap_or_else(|| panic!("{case}: missing or out of order: {step}"));
                        from += at + step.len();
                    }
                    // Before you start is the modal's callout: a numbered list under the callout icon,
                    // each requirement with its docs link.
                    let has_items = !command.install_requires.is_empty();
                    assert_eq!(
                        html.contains("cid:glyph-clipboard-list"),
                        has_items,
                        "{case}"
                    );
                    for requirement in &command.install_requires {
                        let docs_url = requirement.prerequisite.metadata()["docs_url"].clone();
                        assert!(html.contains(docs_url.as_str().unwrap()), "{case}");
                    }
                    assert_eq!(
                        command.prepare.is_some(),
                        steps.download.is_some(),
                        "{case}"
                    );
                    assert!(
                        !html.contains(LICENSE_KEY_PLACEHOLDER),
                        "{case}: a command lacks the key"
                    );
                    // npx needs Node.js on the host, which the script doesn't.
                    assert_eq!(html.contains(shown), cli == CliSource::Npm, "{case}");
                }
            }
        }
    }
}

/// An air-gapped Linux folder installs on either architecture: the download fetches each one's CLI
/// and server, and PostgreSQL's packages for every release only when the server gets its own
/// database.
#[test]
fn an_air_gapped_download_fetches_the_files_every_server_installs_from() {
    use strum::IntoEnumIterator;
    let own_database = ServerInstallSettings {
        air_gapped: true,
        ..settings()
    };
    let existing = ServerInstallSettings {
        external_database: Some(existing_database()),
        ..own_database.clone()
    };
    for arch in ServerArch::iter() {
        for settings in [&own_database, &existing] {
            let compose = settings.air_gapped_assets(InstallMethod::Compose);
            let binary = settings.air_gapped_assets(InstallMethod::Binary);
            assert!(compose.contains(&arch.cli_asset()) && binary.contains(&arch.cli_asset()));
            assert!(compose.contains(&arch.compose_images_asset()));
            assert!(!compose.contains(&arch.server_asset()));
            assert!(binary.contains(&arch.server_asset()));
            for distro in ServerDistro::iter() {
                let packages = distro.postgresql_asset(arch);
                assert!(!compose.contains(&packages));
                assert_eq!(
                    binary.contains(&packages),
                    settings.external_database.is_none()
                );
            }
        }
    }
    let on_windows = windows(own_database);
    assert!(
        on_windows
            .air_gapped_assets(InstallMethod::Binary)
            .is_empty()
    );
}

/// Every setting the installer looks up is one the server reads.
#[test]
fn the_installers_settings_are_the_servers() {
    use clap::CommandFactory;
    use strum::IntoEnumIterator;
    let command = ServerCli::command();
    for setting in InstallerSetting::iter() {
        let id: &str = setting.into();
        assert!(
            command.get_arguments().any(|arg| arg.get_id() == id),
            "{id}"
        );
    }
}
