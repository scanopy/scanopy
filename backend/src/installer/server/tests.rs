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
        fetched: Some(FetchedInstall {
            instance_id: uuid::Uuid::from_u128(7),
            settings,
        }),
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
