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
        arch: ServerArch::Amd64,
        distro: ServerDistro::Debian12,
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

/// The `KEY=value` lines inside the command's `<<EOF` heredoc, with `$DB_PASSWORD` as written.
fn heredoc_env(command: &str) -> Vec<(String, String)> {
    let start = command
        .find("<<EOF\n")
        .expect("the command writes an env file")
        + "<<EOF\n".len();
    let end = start + command[start..].find("\nEOF").unwrap();
    command[start..end]
        .lines()
        .map(|line| {
            let (key, value) = line.split_once('=').expect("KEY=value");
            (key.to_string(), value.to_string())
        })
        .collect()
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
        let env: Vec<_> = heredoc_env(&artifacts.command(method).unwrap().install)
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
        let env: Vec<_> = heredoc_env(&artifacts.command(method).unwrap().install)
            .into_iter()
            .filter(|(key, _)| key != POSTGRES_PASSWORD_VAR)
            .collect();
        let config = load_server_config(&env);
        assert!(config.disable_update_check, "{method:?}");
        // Daemon hosts with no internet use the bundle, so the gateway is the request's call.
        assert!(!config.disable_download_gateway, "{method:?}");
    }
}

/// The air-gapped download fetches the CLI the server installs with, and the CLI fetches the daemon
/// bundle into the folder the server reads it from: next to the compose file, or copied to the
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
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        let prepare = artifacts.command(method).unwrap().prepare.clone().unwrap();
        assert!(prepare.contains("-o scanopy "), "{method:?}");
    }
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
    let env: Vec<_> = heredoc_env(&artifacts.compose.as_ref().unwrap().install)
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
    let compose_env: HashMap<_, _> = heredoc_env(&artifacts.compose.as_ref().unwrap().install)
        .into_iter()
        .collect();
    assert_eq!(compose_env[POSTGRES_PASSWORD_VAR], "$DB_PASSWORD");
    let binary_env: HashMap<_, _> = heredoc_env(&artifacts.binary.install).into_iter().collect();
    assert_eq!(
        binary_env[&crate::server::config::env_var("database_url")],
        NATIVE_DATABASE_URL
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
            let env = heredoc_env(&command.install);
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
        let compose_env: HashMap<_, _> = heredoc_env(&artifacts.compose.as_ref().unwrap().install)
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
    let env = heredoc_env(
        &build_server_install_artifacts(&no_relay, DownloadSource::Scarf)
            .compose
            .unwrap()
            .install,
    );
    assert!(!env.iter().any(|(key, _)| key.starts_with("SCANOPY_SMTP_")));
}

/// The password lines run under the paste wrapper's `set -e`. A first run has no `.env` to
/// read, and a later run keeps the password the first one wrote.
#[test]
fn a_compose_install_generates_a_password_first_and_keeps_it_after() {
    let install = build_server_install_artifacts(&settings(), DownloadSource::Scarf)
        .compose
        .unwrap()
        .install;
    // From the line after the step's announcement, so the script prints only the password.
    let announced = install
        .find("echo '==> Generate a database password")
        .unwrap();
    let start = announced + install[announced..].find('\n').unwrap() + 1;
    let end = install.find("echo '==> Write your settings").unwrap();
    let script = format!("set -e\n{}printf %s \"$DB_PASSWORD\"", &install[start..end]);
    let run = |dir: &std::path::Path| {
        let output = std::process::Command::new("/bin/bash")
            .arg("-c")
            .arg(&script)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let generated = run(dir.path());
    assert!(!generated.is_empty());
    std::fs::write(
        dir.path().join(".env"),
        format!("{POSTGRES_PASSWORD_VAR}=kept\n"),
    )
    .unwrap();
    assert_eq!(run(dir.path()), "kept");
}

/// Pasted outside the copied folder, the offline install stops before its first step and
/// says where to run it, and the file it looks for is one the download step creates.
#[test]
fn an_air_gapped_install_outside_the_copied_folder_stops_first() {
    let artifacts = build_server_install_artifacts(
        &ServerInstallSettings {
            air_gapped: true,
            ..settings()
        },
        DownloadSource::Scarf,
    );
    // Only what the paste wrapper needs is on PATH, so a step after the check fails to
    // find docker, sudo or uname instead of running them.
    let bin = tempfile::tempdir().unwrap();
    for tool in ["bash", "mktemp", "cat", "rm"] {
        let path = ["/usr/bin", "/bin"]
            .iter()
            .map(|dir| std::path::Path::new(dir).join(tool))
            .find(|path| path.exists())
            .unwrap();
        std::os::unix::fs::symlink(path, bin.path().join(tool)).unwrap();
    }
    for method in [InstallMethod::Compose, InstallMethod::Binary] {
        let command = artifacts.command(method).unwrap();
        let empty = tempfile::tempdir().unwrap();
        let output = std::process::Command::new("/bin/bash")
            .arg("-c")
            .arg(&command.install)
            .current_dir(empty.path())
            .env_clear()
            .env("PATH", bin.path())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        // After the step's own announcement, the message is the only output.
        assert_eq!(
            stdout
                .lines()
                .filter(|line| !line.starts_with("==> "))
                .collect::<Vec<_>>()
                .join("\n"),
            "Run this inside the scanopy folder you copied over: cd into it, then run the command again.",
            "{method:?}: {stderr}"
        );
        assert!(stderr.is_empty(), "{method:?} ran a later step: {stderr}");
        let marker = command
            .install
            .lines()
            .find_map(|line| line.strip_prefix("[ -f ")?.split(' ').next())
            .unwrap();
        assert!(
            command
                .prepare
                .as_deref()
                .unwrap()
                .split_whitespace()
                .any(|word| word == marker || word.ends_with(&format!("/{marker}"))),
            "{method:?} checks for {marker}, which the download step doesn't create"
        );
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
        assert!(command.prepare.as_deref().unwrap().contains("curl"));
    }
    let compose = artifacts.compose.as_ref().unwrap();
    assert!(
        compose
            .install
            .contains(&format!("docker load -i {IMAGES_ARCHIVE}"))
    );
    assert!(compose.install.contains("--pull never"));
    let binary = &artifacts.binary;
    let prepare = binary.prepare.as_deref().unwrap();
    assert_eq!(
        prepare.matches("scanopy-server-linux").count(),
        1,
        "one server binary download"
    );
    // apt reads only the archive the download saved, never the host's own sources.
    assert!(binary.install.contains(POSTGRESQL_ARCHIVE));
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
        assert!(binary.contains(&format!("daemon install {NATIVE_DAEMON_INSTALL}")));
    }
}

fn all_text(command: &ServerInstallCommand) -> String {
    format!(
        "{}\n{}",
        command.prepare.as_deref().unwrap_or(""),
        command.install
    )
}

/// On an OS with no packaged PostgreSQL, the download needs no Docker and the server step
/// stops until the user has installed PostgreSQL.
#[test]
fn an_air_gapped_binary_on_another_os_leaves_postgresql_to_the_user() {
    let artifacts = build_server_install_artifacts(
        &ServerInstallSettings {
            air_gapped: true,
            distro: ServerDistro::Other,
            ..settings()
        },
        DownloadSource::Scarf,
    );
    let binary = &artifacts.binary;
    let prepare = binary.prepare.as_deref().unwrap();
    assert!(prepare.contains("scanopy-server-linux-amd64\""));
    assert!(!prepare.contains("docker run"), "no PostgreSQL container");
    assert!(binary.install.contains(r#"[ "$(uname -m)" != "x86_64" ]"#));
    assert!(binary.install.contains("! command -v psql"));
    assert!(!binary.install.contains("apt-get"));
    assert!(!binary.install.contains("os-release"));
}

/// The download runs on another machine, so it fetches for the server's chosen architecture
/// and release, and the server step refuses to run on any other.
#[test]
fn an_air_gapped_download_is_for_the_chosen_architecture_and_release() {
    let artifacts = build_server_install_artifacts(
        &ServerInstallSettings {
            air_gapped: true,
            arch: ServerArch::Arm64,
            distro: ServerDistro::Ubuntu2404,
            ..settings()
        },
        DownloadSource::Scarf,
    );
    let binary_prepare = artifacts.binary.prepare.as_deref().unwrap();
    assert!(binary_prepare.contains("scanopy-server-linux-arm64\""));
    assert!(!binary_prepare.contains("scanopy-server-linux-amd64"));
    assert!(binary_prepare.contains("scanopy-linux-arm64\""));
    // The release job collects the packages in the server's architecture, from the mirror that
    // serves it, by a container in its own architecture.
    let packages =
        postgresql_packages_script(ServerDistro::Ubuntu2404, ServerArch::Arm64, "/out").unwrap();
    assert!(packages.contains("-o APT::Architecture=arm64"));
    assert!(packages.contains("deb http://ports.ubuntu.com/ubuntu-ports noble main"));
    assert!(packages.contains("--platform \"linux/$(docker info"));
    assert!(packages.contains("ubuntu:24.04"));
    assert!(
        artifacts.binary.install.contains(
            r#"[ "$(uname -m)" != "aarch64" ] || [ "$ID $VERSION_ID" != "ubuntu 24.04" ]"#
        )
    );
    assert!(
        artifacts
            .compose
            .unwrap()
            .install
            .contains(r#"[ "$(uname -m)" != "aarch64" ]"#)
    );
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

/// The `KEY=value` lines inside the command's `@"` here-string, with `${DbPassword}` as written.
fn herestring_env(command: &str) -> Vec<(String, String)> {
    let start = command
        .find("@\"\n")
        .expect("the command writes an env file")
        + "@\"\n".len();
    let end = start + command[start..].find("\n\"@").unwrap();
    command[start..end]
        .lines()
        .map(|line| {
            let (key, value) = line.split_once('=').expect("KEY=value");
            (key.to_string(), value.to_string())
        })
        .collect()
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
        let config = load_server_config(&herestring_env(&artifacts.binary.install));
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
        assert_eq!(config.database_url, windows::WINDOWS_DATABASE_URL);
        // The password the here-string expands is the one generated or kept before it.
        let install = &artifacts.binary.install;
        let generated = install.find("$DbPassword = New-Secret").unwrap();
        let kept = install.find("$DbPassword = $Written").unwrap();
        let written = install.find("@\"\n").unwrap();
        assert!(generated < written && kept < written);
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
        assert!(install.contains(&format!(
            "WriteAllText(\"{}\"",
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
    let config = load_server_config(&herestring_env(&command.install));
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
            load_server_config(&herestring_env(&command.install)).database_url,
            "postgresql://scanopy_app:<DATABASE_PASSWORD>@db.example.com:5432/scanopy"
        );
    }
}

/// Windows offers no Compose install, and the server is built for amd64 only.
#[test]
fn windows_offers_the_binary_on_amd64_only() {
    let artifacts = build_server_install_artifacts(&windows(settings()), DownloadSource::Scarf);
    assert!(artifacts.command(InstallMethod::Compose).is_none());
    assert!(windows(settings()).validate().is_ok());
    let arm = windows(ServerInstallSettings {
        arch: ServerArch::Arm64,
        ..settings()
    });
    assert!(arm.validate().is_err());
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
                for distro in [ServerDistro::Debian12, ServerDistro::Other] {
                    for integrated_daemon in [false, true] {
                        let settings = ServerInstallSettings {
                            os,
                            air_gapped,
                            external_database: external_database.clone(),
                            distro,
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
                    .arch_check
                    .iter()
                    .map(|check| check.expected.clone())
                    .chain(command.os_check.iter().map(|check| check.expected.clone()))
                    .chain(
                        command
                            .install_requires
                            .iter()
                            .map(|r| r.purpose.description().to_string()),
                    )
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
                let has_items =
                    command.arch_check.is_some() || !command.install_requires.is_empty();
                assert_eq!(
                    html.contains("cid:glyph-clipboard-list"),
                    has_items,
                    "{case}"
                );
                assert_eq!(
                    html.contains("https://docs.docker.com/engine/install/"),
                    !command.install_requires.is_empty(),
                    "{case}"
                );
                assert_eq!(
                    command.prepare.is_some(),
                    steps.download.is_some(),
                    "{case}"
                );
                // Every air-gapped Linux download is checked against the server first.
                assert_eq!(
                    command.arch_check.is_some(),
                    air_gapped && os == ServerOs::Linux,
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

/// An air-gapped download fetches the Compose images for a Compose install, PostgreSQL's packages
/// for a binary install with its own database on a packaged release, and nothing more otherwise.
/// The install reads each by the name it is saved as.
#[test]
fn an_air_gapped_download_fetches_the_files_its_install_reads() {
    let arm = ServerInstallSettings {
        air_gapped: true,
        arch: ServerArch::Arm64,
        distro: ServerDistro::Ubuntu2404,
        ..settings()
    };
    assert_eq!(
        arm.air_gapped_assets(InstallMethod::Compose),
        vec![(
            "scanopy-compose-images-arm64.tar".to_string(),
            IMAGES_ARCHIVE
        )]
    );
    assert_eq!(
        arm.air_gapped_assets(InstallMethod::Binary),
        vec![(
            "scanopy-postgresql-ubuntu2404-arm64.tar".to_string(),
            POSTGRESQL_ARCHIVE
        )]
    );
    let render = |settings: &ServerInstallSettings| {
        render_server_install(
            settings,
            DownloadSource::Scarf,
            None,
            &ServerInstallValues::placeholders(),
        )
    };
    assert!(
        render(&arm)
            .binary
            .install
            .contains(&format!("tar -xf {POSTGRESQL_ARCHIVE}"))
    );
    assert!(
        render(&arm)
            .compose
            .unwrap()
            .install
            .contains(&format!("docker load -i {IMAGES_ARCHIVE}"))
    );

    for no_packages in [
        ServerInstallSettings {
            external_database: Some(existing_database()),
            ..arm.clone()
        },
        ServerInstallSettings {
            distro: ServerDistro::Other,
            ..arm.clone()
        },
        ServerInstallSettings {
            os: ServerOs::Windows,
            arch: ServerArch::Amd64,
            ..arm.clone()
        },
    ] {
        assert!(
            no_packages
                .air_gapped_assets(InstallMethod::Binary)
                .is_empty(),
            "{no_packages:?}"
        );
    }
}

/// Before you start asks for the server's OS release only where the install checks it: an
/// air-gapped binary install that brings PostgreSQL's packages for one release. It prints what
/// the install compares.
#[test]
fn the_os_release_check_shows_only_where_the_install_checks_the_release() {
    let os_check = |method: InstallMethod, settings: &ServerInstallSettings| {
        build_server_install_artifacts_with_license_server(settings, DownloadSource::Scarf, None)
            .command(method)
            .and_then(|command| command.os_check.clone())
    };
    let air_gapped = ServerInstallSettings {
        air_gapped: true,
        distro: ServerDistro::Debian12,
        ..settings()
    };
    assert_eq!(
        os_check(InstallMethod::Binary, &air_gapped).map(|check| check.expected),
        Some("debian 12".to_string())
    );
    assert_eq!(os_check(InstallMethod::Compose, &air_gapped), None);
    for other in [
        ServerInstallSettings {
            air_gapped: false,
            ..air_gapped.clone()
        },
        ServerInstallSettings {
            distro: ServerDistro::Other,
            ..air_gapped.clone()
        },
        ServerInstallSettings {
            external_database: Some(existing_database()),
            ..air_gapped.clone()
        },
        ServerInstallSettings {
            os: ServerOs::Windows,
            ..air_gapped.clone()
        },
    ] {
        assert_eq!(os_check(InstallMethod::Binary, &other), None);
    }
}

/// The server reads the email password as typed, from the file bash writes.
#[cfg(unix)]
#[test]
fn an_email_password_with_special_characters_reaches_the_server_as_typed() {
    for password in [
        "plain-Pass.1",
        r##"#p a\s$x'"q`\"##,
        "$HOME `id` $(id)",
        r"\$x \\ \n",
        "pass#word é%",
    ] {
        let script = render_server_install(
            &settings(),
            DownloadSource::Scarf,
            None,
            &ServerInstallValues {
                smtp_password: Some(password.to_string()),
                ..ServerInstallValues::placeholders()
            },
        )
        .command(InstallMethod::Compose)
        .unwrap()
        .install
        .clone();
        let start = script.find("cat > .env <<EOF").unwrap();
        let end = start + script[start..].find("\nEOF\n").unwrap() + "\nEOF\n".len();
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new("bash")
            .args(["-c", &script[start..end]])
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(status.success());
        let read = dotenvy::from_path_iter(dir.path().join(".env"))
            .unwrap()
            .map(|line| line.unwrap())
            .find(|(key, _)| key == "SCANOPY_SMTP_PASSWORD")
            .unwrap()
            .1;
        assert_eq!(read, password);
    }
}
