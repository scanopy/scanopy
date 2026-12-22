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
        let args = cli_install_args(&artifacts.binary.install);
        assert_eq!(
            args.license_key.as_deref(),
            Some(LICENSE_KEY_PLACEHOLDER),
            "{os:?}"
        );
        assert!(args.non_production, "{os:?}");
        assert!(!args.docker, "{os:?}");
        assert!(args.no_download_gateway, "{os:?}");
        assert_eq!(
            args.smtp_password.as_deref(),
            Some(SMTP_PASSWORD_PLACEHOLDER),
            "{os:?}"
        );
        assert_eq!(
            args.database_password.as_deref(),
            Some(DATABASE_PASSWORD_PLACEHOLDER),
            "{os:?}"
        );
    }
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
    file.to_string()
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, _)| (key.to_string(), file.get(key).unwrap()))
        .collect()
}

/// The settings a Linux command writes, as the server reads them.
fn linux_env(command: &str) -> Vec<(String, String)> {
    pairs(&written_settings(command, "umask 077; echo '"))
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
        binary_env[&crate::server::config::env_var("database_url")],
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
fn repeat(file: &str, installed: bool) -> ServerInstallValues {
    ServerInstallValues {
        license_key: "new-key".into(),
        local_database_password: "generated".into(),
        earlier: Some(EarlierInstall {
            installed,
            settings: SettingsFile::parse(file),
            stack: Some(ComposeStack::from_settings(
                "/srv/scanopy".into(),
                &SettingsFile::parse(file),
            )),
            backup_suffix: "before".into(),
            ..Default::default()
        }),
        ..ServerInstallValues::placeholders()
    }
}

fn repeated(
    file: &str,
    installed: bool,
    settings: &ServerInstallSettings,
    method: InstallMethod,
) -> (SettingsFile, NewSettings) {
    let new = repeat(file, installed).new_settings(settings, None, method);
    (SettingsFile::parse(&new.text), new)
}

/// A repeat install changes the settings the setup sets and keeps the rest of the file: comments,
/// a value that spans lines, and what the user added.
#[test]
fn a_repeat_install_keeps_what_the_user_added() {
    let providers = "[{\"name\":\"Okta\",\n  \"secret\":\"a$b'c\"}]";
    let own = format!(
        "# our notes\nSCANOPY_LICENSE_KEY=old\nSCANOPY_OIDC_PROVIDERS=\"{}\"\nPOSTGRES_PASSWORD='kept #1'\n",
        providers.replace('"', "\\\"").replace('$', "\\$")
    );
    let (file, new) = repeated(&own, true, &settings(), InstallMethod::Compose);
    assert_eq!(
        file.get("SCANOPY_OIDC_PROVIDERS").as_deref(),
        Some(providers)
    );
    assert_eq!(file.get(POSTGRES_PASSWORD_VAR).as_deref(), Some("kept #1"));
    assert_eq!(file.get("SCANOPY_LICENSE_KEY").as_deref(), Some("new-key"));
    assert!(new.text.starts_with("# our notes\n"));
    assert_eq!(new.backup_suffix.as_deref(), Some("before"));
    // Again, with nothing left to change.
    let (_, again) = repeated(&new.text, true, &settings(), InstallMethod::Compose);
    assert_eq!(again.text, new.text);
    assert_eq!(again.backup_suffix, None);
}

/// The database in the file holds the server's data, so an install never swaps it for an empty one.
#[test]
fn a_repeat_install_keeps_its_database() {
    let url_key = crate::server::config::env_var("database_url");
    let external = "postgresql://me:pw@db.internal:5433/scans";
    let file = format!("{url_key}={external}\nPOSTGRES_REPLICAS=0\n");
    for installed in [true, false] {
        for method in [InstallMethod::Compose, InstallMethod::Binary] {
            let (after, new) = repeated(&file, installed, &settings(), method);
            assert_eq!(after.get(&url_key).as_deref(), Some(external));
            assert_eq!(after.get(POSTGRES_PASSWORD_VAR), None);
            assert_eq!(new.local_password, None);
        }
    }
    // The local database keeps its password, which the script sets on the role again.
    let local = format!("{url_key}={}\n", native_database_url("first"));
    let (after, new) = repeated(&local, true, &settings(), InstallMethod::Binary);
    assert_eq!(after.get(&url_key), Some(native_database_url("first")));
    assert_eq!(new.local_password.as_deref(), Some("first"));
    assert!(new.kept_password);

    // A setup on an existing database: the command's password reaches the same database, and a
    // database the user moved to by hand stays.
    let on_external = ServerInstallSettings {
        external_database: Some(existing_database()),
        ..settings()
    };
    let same = existing_database()
        .url()
        .replace(DATABASE_PASSWORD_PLACEHOLDER, "old");
    let (after, _) = repeated(
        &format!("{url_key}={same}\n"),
        true,
        &on_external,
        InstallMethod::Compose,
    );
    assert_ne!(after.get(&url_key), Some(same));
    let (after, _) = repeated(&file, true, &on_external, InstallMethod::Compose);
    assert_eq!(after.get(&url_key).as_deref(), Some(external));
    // After an uninstall the new setup names its database.
    let (after, _) = repeated(&file, false, &on_external, InstallMethod::Compose);
    assert_ne!(after.get(&url_key).as_deref(), Some(external));
}

/// After an uninstall the new setup's choices apply, so one it leaves off goes off, and settings no
/// setup has stay.
#[test]
fn a_reinstall_takes_the_new_setups_choices() {
    let file = "SCANOPY_DISABLE_REGISTRATION=true\nSCANOPY_METRICS_TOKEN=t\nCOMPOSE_PROFILES=integrated-daemon,mine\n";
    let plain = ServerInstallSettings::default();
    let (after, _) = repeated(file, false, &plain, InstallMethod::Compose);
    assert_eq!(after.get("SCANOPY_DISABLE_REGISTRATION"), None);
    assert_eq!(after.get("SCANOPY_METRICS_TOKEN").as_deref(), Some("t"));
    assert_eq!(after.get("COMPOSE_PROFILES").as_deref(), Some("mine"));
    let (after, _) = repeated(file, true, &plain, InstallMethod::Compose);
    assert_eq!(
        after.get("SCANOPY_DISABLE_REGISTRATION").as_deref(),
        Some("true")
    );
}

/// The server refuses a setting given both ways, so one read from a file stays that way.
#[test]
fn a_setting_read_from_a_file_is_not_set_twice() {
    let file =
        "SCANOPY_LICENSE_KEY_FILE=/run/secrets/key\nSCANOPY_DATABASE_URL_FILE=/run/secrets/db\n";
    let (after, new) = repeated(file, true, &settings(), InstallMethod::Compose);
    assert_eq!(after.get("SCANOPY_LICENSE_KEY"), None);
    assert_eq!(after.get(POSTGRES_PASSWORD_VAR), None);
    assert_eq!(new.local_password, None);
}

/// A stack started under another name or with override files starts the same way again, and the
/// settings file remembers both once Docker has forgotten them.
#[test]
fn a_custom_compose_stack_starts_the_same_way_again() {
    let mut file = SettingsFile::parse("A=1\n");
    let stack = ComposeStack {
        folder: "/srv/scanopy".into(),
        project: "mine".into(),
        files: vec![COMPOSE_FILE.into(), "override.yml".into()],
    };
    stack.save_to(&mut file);
    let read_back = ComposeStack::from_settings("/srv/scanopy".into(), &file);
    assert_eq!(read_back, stack);
    let command = read_back.command();
    assert!(command.contains("-p 'mine'") && command.contains("-f 'override.yml'"));
}

/// Docker Compose uses the last of two lines for one key, and a change leaves one.
#[test]
fn a_repeated_setting_is_read_as_the_server_reads_it() {
    let mut file = SettingsFile::parse("P=one\nexport P='two'\nQ=x # note\n");
    let read = if cfg!(windows) { "one" } else { "two" };
    assert_eq!(file.get("P").as_deref(), Some(read));
    assert_eq!(file.get("Q").as_deref(), Some("x"));
    for value in ["three", "it's $HOME \\ \" `id` #4", "$x`y\\z\" #"] {
        file.set("P", value);
        assert_eq!(file.get("P").as_deref(), Some(value));
        assert_eq!(file.to_string().matches("P=").count(), 1);
    }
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
    assert!(binary.install.contains("\nset -e\n"));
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

/// Every step is pasted into whatever shell the machine has, so bash runs it, comments
/// included, with the terminal left as stdin.
#[test]
fn every_step_runs_in_bash_from_any_shell() {
    for air_gapped in [false, true] {
        let artifacts = build_server_install_artifacts(
            &ServerInstallSettings {
                air_gapped,
                integrated_daemon: true,
                ..settings()
            },
            DownloadSource::Scarf,
        );
        for method in [InstallMethod::Compose, InstallMethod::Binary] {
            let command = artifacts.command(method).unwrap();
            for step in command.prepare.iter().chain([&command.install]) {
                let lines: Vec<_> = step.lines().collect();
                assert_eq!(
                    lines.first(),
                    Some(
                        &"SCANOPY_SCRIPT_FILE=\"$(mktemp)\" && cat > \"$SCANOPY_SCRIPT_FILE\" <<'SCANOPY_SCRIPT'"
                    )
                );
                assert!(
                    lines
                        .last()
                        .is_some_and(|line| line.starts_with("bash \"$SCANOPY_SCRIPT_FILE\";"))
                );
                assert_eq!(lines.iter().filter(|line| **line == SCRIPT_END).count(), 1);
            }
        }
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
        "umask 077; echo '"
    };
    format!(
        "{}\n{}\n{}",
        command.prepare.as_deref().unwrap_or(""),
        command.install,
        written_settings(&command.install, marker)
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
        assert!(install.contains(&format!("WriteAllBytes(\"{}\"", windows::WINDOWS_ENV_FILE)));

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
                        command.install.contains("systemctl cat postgresql"),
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
                let case = format!("{os:?} air_gapped={air_gapped} {method:?}");
                let steps = command.steps("the-key");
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
