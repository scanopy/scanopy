//! Tests for slot discovery and selection — the logic that decides *which* daemon on a host an
//! `install`/`uninstall` command acts on. The filesystem side is exercised against a temp config
//! base; the decision side is a pure function of what was discovered, so it needs neither a
//! terminal nor root.

use super::*;
use crate::daemon::shared::config::DaemonArgs;
use prompt::installed_line;

/// Write a daemon `config.json` for `slot` under `base`, as an installed daemon would have after
/// its handshake (server-assigned name and id cached, plus the key it authenticates with).
fn write_install(base: &Path, slot: &str, name: Option<&str>, key: &str) -> Uuid {
    let id = Uuid::new_v4();
    let dir = base.join(slot);
    std::fs::create_dir_all(&dir).unwrap();
    let config = serde_json::json!({
        "name": name,
        "id": name.map(|_| id.to_string()),
        "daemon_api_key": key,
        "daemon_port": AppConfig::default().daemon_port,
    });
    std::fs::write(
        dir.join("config.json"),
        serde_json::to_string(&config).unwrap(),
    )
    .unwrap();
    id
}

#[test]
fn discovers_every_install_under_a_config_base() {
    let base = tempfile::tempdir().unwrap();
    let edge_id = write_install(base.path(), DEFAULT_NAME, Some("edge-01"), "key-a");
    write_install(base.path(), "scanopy-daemon-2", Some("edge-02"), "key-b");
    // A daemon installed but not yet connected has no server-assigned name or id yet.
    write_install(base.path(), "scanopy-daemon-3", None, "key-c");
    // Not an install: a stray directory with no config.
    std::fs::create_dir_all(base.path().join("logs")).unwrap();

    let found = installed_in(base.path());

    assert_eq!(found.len(), 3, "found {found:?}");
    let edge = found.iter().find(|i| i.slot == DEFAULT_NAME).unwrap();
    assert_eq!(edge.name.as_deref(), Some("edge-01"));
    assert_eq!(edge.daemon_id, Some(edge_id));
    assert_eq!(edge.api_key.as_deref(), Some("key-a"));

    let unconnected = found.iter().find(|i| i.slot == "scanopy-daemon-3").unwrap();
    assert_eq!(unconnected.name, None);
    assert_eq!(unconnected.daemon_id, None);
}

#[test]
fn an_install_is_selectable_by_name_slot_service_id_or_daemon_id() {
    let base = tempfile::tempdir().unwrap();
    let id = write_install(base.path(), "scanopy-daemon-2", Some("edge-02"), "key-b");
    let found = installed_in(base.path());
    let entry = &found[0];

    for selector in [
        "edge-02",
        "EDGE-02",
        "scanopy-daemon-2",
        &id.to_string(),
        &id.simple().to_string(),
    ] {
        assert!(entry.matches(selector), "{selector} should select edge-02");
    }
    assert!(!entry.matches("edge-01"));
}

/// The core of the multi-instance regression: with a daemon already installed, a command whose key
/// matches nothing must never resolve onto that existing install. Overwriting it is what silently
/// destroyed the first daemon.
#[test]
fn an_unrecognised_key_never_resolves_onto_an_existing_install() {
    let base = tempfile::tempdir().unwrap();
    write_install(base.path(), DEFAULT_NAME, Some("edge-01"), "key-a");
    let installed = installed_in(base.path());

    let resolution = resolve_install_target(&installed, None, None, Some("key-b")).unwrap();

    assert_eq!(resolution, Resolution::Ambiguous);
}

#[test]
fn resolution_prefers_an_explicit_selector_then_a_matching_key() {
    let base = tempfile::tempdir().unwrap();
    write_install(base.path(), DEFAULT_NAME, Some("edge-01"), "key-a");
    write_install(base.path(), "scanopy-daemon-2", Some("edge-02"), "key-b");
    let installed = installed_in(base.path());
    let index_of = |name: &str| {
        installed
            .iter()
            .position(|i| i.name.as_deref() == Some(name))
    };

    // An explicit selector wins even when another install holds the key being installed.
    let by_selector =
        resolve_install_target(&installed, Some("edge-02"), None, Some("key-a")).unwrap();
    assert_eq!(
        by_selector,
        Resolution::Resolved(SlotTarget::Existing(index_of("edge-02").unwrap()))
    );

    // Re-running an install command against the daemon that already holds that key updates it in
    // place rather than allocating a second slot.
    let by_key = resolve_install_target(&installed, None, None, Some("key-a")).unwrap();
    assert_eq!(
        by_key,
        Resolution::Resolved(SlotTarget::Existing(index_of("edge-01").unwrap()))
    );
}

/// Installs predating slots were namespaced by `--name`, and provisioning scripts still pass it.
/// While such an install exists, a command carrying its name has to keep landing on it — otherwise
/// rotating that daemon's key would quietly leave a duplicate install behind. A name matching no
/// install carries no such meaning and must not hijack the resolution.
#[test]
fn a_name_matching_an_install_from_before_slots_still_targets_it() {
    let base = tempfile::tempdir().unwrap();
    write_install(base.path(), "eth0", Some("edge-01"), "key-a");
    let installed = installed_in(base.path());

    let rekeyed =
        resolve_install_target(&installed, None, Some("eth0"), Some("rotated-key")).unwrap();
    assert_eq!(
        rekeyed,
        Resolution::Resolved(SlotTarget::Existing(0)),
        "re-keying the eth0 install must update it, not add a second one"
    );

    let unrelated =
        resolve_install_target(&installed, None, Some("iot"), Some("rotated-key")).unwrap();
    assert_eq!(unrelated, Resolution::Ambiguous);
}

#[test]
fn a_first_install_takes_the_default_slot() {
    let resolution = resolve_install_target(&[], None, None, Some("key-a")).unwrap();

    assert_eq!(
        resolution,
        Resolution::Resolved(SlotTarget::New(DEFAULT_NAME.to_string()))
    );
}

/// The server puts `--instance <daemon id>` on the install command of any daemon that has checked
/// in, so that command is also what you run to rebuild a dead host — where nothing matches it yet.
/// Refusing there would leave the operator holding a command they cannot run, so an unmatched
/// selector falls through to the ordinary resolution instead of failing.
#[test]
fn a_selector_for_a_daemon_that_is_not_installed_here_still_installs() {
    let fresh_host = resolve_install_target(&[], Some("edge-99"), None, Some("key-a")).unwrap();
    assert_eq!(
        fresh_host,
        Resolution::Resolved(SlotTarget::New(DEFAULT_NAME.to_string())),
        "reinstalling onto a rebuilt host must proceed, not error"
    );

    // On a host that *does* run daemons, an unmatched selector must still not silently land on one
    // of them — that decision stays with the operator.
    let base = tempfile::tempdir().unwrap();
    write_install(base.path(), DEFAULT_NAME, Some("edge-01"), "key-a");
    let installed = installed_in(base.path());
    let busy_host =
        resolve_install_target(&installed, Some("edge-99"), None, Some("other-key")).unwrap();
    assert_eq!(busy_host, Resolution::Ambiguous);
}

/// The regression check: a second daemon installed on a host that already runs one must get its
/// own service and its own config directory, or installing it destroys the first.
#[test]
fn extra_daemons_get_their_own_service_and_config_directory() {
    let base = tempfile::tempdir().unwrap();
    write_install(base.path(), DEFAULT_NAME, Some("edge-01"), "key-a");
    let installed = installed_in(base.path());

    let second = next_free_slot(&installed);
    assert_ne!(second, DEFAULT_NAME);
    assert_ne!(service_id(&second), service_id(DEFAULT_NAME));
    assert_ne!(system_config_dir(&second), system_config_dir(DEFAULT_NAME));

    // And a third, once the second is taken.
    write_install(base.path(), &second, Some("edge-02"), "key-b");
    let installed = installed_in(base.path());
    let third = next_free_slot(&installed);
    assert!(![DEFAULT_NAME, second.as_str()].contains(&third.as_str()));
    assert_ne!(service_id(&third), service_id(&second));
    assert_ne!(system_config_dir(&third), system_config_dir(&second));
}

/// Daemons installed before slots existed were registered under a service id derived from their
/// `--name`. That derivation has to keep producing the same id, or those services become
/// unreachable to `uninstall`.
#[test]
fn installs_predating_slots_keep_the_service_id_they_were_registered_under() {
    assert_eq!(service_id("edge-01"), "scanopy-daemon-edge-01");
    assert_eq!(
        service_id("scanopy-daemon-home-network"),
        "scanopy-daemon-scanopy-daemon-home-network"
    );
    // …while an allocated slot is its own service id rather than doubling the prefix.
    assert_eq!(service_id("scanopy-daemon-2"), "scanopy-daemon-2");
}

/// Every daemon runs an HTTP listener and binds 0.0.0.0 by default, so two on one host cannot
/// share a port — the second exits with "Address already in use" and its service crash-loops. The
/// install command carries no port, so the installer has to keep them apart itself.
#[test]
fn a_second_daemon_is_moved_off_the_port_the_first_one_listens_on() {
    let base = tempfile::tempdir().unwrap();
    write_install(base.path(), DEFAULT_NAME, Some("edge-01"), "key-a");
    let installed = installed_in(base.path());
    let default_port = AppConfig::default().daemon_port;

    assert!(port_conflict(&installed, "scanopy-daemon-2", default_port).is_some());
    let second = next_free_port(&installed, "scanopy-daemon-2");
    assert_ne!(second, default_port);

    // Re-running an install against the daemon that already owns the port is not a conflict with
    // itself, so a reconfigure must not shunt a working daemon onto a new port.
    assert!(port_conflict(&installed, DEFAULT_NAME, default_port).is_none());
    assert_eq!(next_free_port(&installed, DEFAULT_NAME), default_port);
}

/// A `config.json` written before the site rename (`network_id`, a `"scope":"Network"` target) is
/// discovered with its identity, and discovery leaves the file as it was.
#[test]
fn an_install_from_before_the_site_rename_is_discovered_untouched() {
    let base = tempfile::tempdir().unwrap();
    let id = Uuid::new_v4();
    let path = base.path().join("config.json");
    let raw = serde_json::json!({
        "name": "edge-01",
        "id": id,
        "daemon_api_key": "key-a",
        "daemon_port": 60074,
        "network_id": Uuid::new_v4(),
        "integration_targets": [{ "scope": "Network", "credential_id": Uuid::new_v4() }],
    })
    .to_string();
    std::fs::write(&path, &raw).unwrap();

    let found = installed_in(base.path());

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name.as_deref(), Some("edge-01"));
    assert_eq!(found[0].daemon_id, Some(id));
    assert_eq!(found[0].api_key.as_deref(), Some("key-a"));
    assert_eq!(found[0].daemon_port, 60074);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
}

fn uninstall_args(name: Option<&str>, all: bool) -> UninstallArgs {
    UninstallArgs {
        name: name.map(str::to_string),
        all,
        purge: false,
    }
}

#[test]
fn uninstall_resolves_the_only_install_without_being_told() {
    let base = tempfile::tempdir().unwrap();
    write_install(base.path(), "scanopy-daemon-2", Some("edge-02"), "key-b");
    let installed = installed_in(base.path());

    let targets = uninstall_targets(&installed, &uninstall_args(None, false)).unwrap();

    assert_eq!(targets, vec!["scanopy-daemon-2".to_string()]);
}

#[test]
fn uninstall_selects_by_daemon_name_and_removes_all_on_request() {
    let base = tempfile::tempdir().unwrap();
    write_install(base.path(), DEFAULT_NAME, Some("edge-01"), "key-a");
    write_install(base.path(), "scanopy-daemon-2", Some("edge-02"), "key-b");
    let installed = installed_in(base.path());

    let one = uninstall_targets(&installed, &uninstall_args(Some("edge-02"), false)).unwrap();
    assert_eq!(one, vec!["scanopy-daemon-2".to_string()]);

    let every = uninstall_targets(&installed, &uninstall_args(None, true)).unwrap();
    assert_eq!(every.len(), 2);
    assert!(every.contains(&DEFAULT_NAME.to_string()));
}

/// A half-removed install (service still registered, config already gone) is invisible to
/// discovery, so an explicit selector has to fall through to the paths for that name — otherwise
/// there is no way left to deregister the service.
#[test]
fn uninstall_falls_through_to_a_selector_that_matches_nothing_installed() {
    let targets = uninstall_targets(&[], &uninstall_args(Some("edge-01"), false)).unwrap();

    assert_eq!(targets, vec!["edge-01".to_string()]);
}

fn installed_entry(slot: &str, name: Option<&str>) -> Installed {
    Installed {
        slot: slot.to_string(),
        config_path: PathBuf::from(format!("/etc/scanopy/{slot}/config.json")),
        name: name.map(str::to_string),
        daemon_id: name.map(|_| Uuid::new_v4()),
        api_key: Some("key".to_string()),
        daemon_port: AppConfig::default().daemon_port,
        mode: None,
        server_url: None,
    }
}

/// The choices a prompt offers, read from its `x) …` lines.
fn offered_choices(prompt: &str) -> Vec<String> {
    let choices = prompt.split("What do you want to do?").nth(1).unwrap();
    choices
        .lines()
        .filter_map(|line| line.trim_start().split_once(") "))
        .map(|(choice, _)| choice.to_string())
        .collect()
}

/// The prompt offers exactly the answers `choose_ambiguous_target` accepts — `n` and each listed
/// number, one line apiece — and never collapses them into a range like `[1-1]`.
#[test]
fn ambiguous_target_prompt_offers_exactly_the_accepted_answers() {
    for count in 1..=3 {
        let installed: Vec<Installed> = (1..=count)
            .map(|i| installed_entry(&format!("scanopy-daemon-{i}"), Some("edge")))
            .collect();
        let prompt = ambiguous_target_prompt(&installed);

        let mut expected = vec!["n".to_string()];
        expected.extend((1..=count).map(|i| i.to_string()));
        assert_eq!(offered_choices(&prompt), expected, "{prompt}");

        for (index, entry) in installed.iter().enumerate() {
            assert!(
                prompt.contains(&format!("{}) {}", index + 1, installed_line(entry))),
                "install {} is not listed: {prompt}",
                index + 1
            );
        }
        assert!(!prompt.contains("1-1") && !prompt.contains(&format!("1-{count}")));
        assert!(!prompt.to_lowercase().contains("re-key"), "{prompt}");
        assert!(prompt.trim_end().ends_with("Choice [n]:"));
    }
}

/// A connected install is named by its server-assigned name; one that never connected has only
/// its slot, and says so rather than presenting the default name as a daemon the operator chose.
#[test]
fn ambiguous_target_prompt_names_connected_and_never_connected_installs() {
    let connected = installed_entry("scanopy-daemon-2", Some("edge-02"));
    let fresh = installed_entry(DEFAULT_NAME, None);
    let prompt = ambiguous_target_prompt(&[connected, fresh]);

    let lines: Vec<&str> = prompt
        .lines()
        .filter(|l| l.starts_with("  1) ") || l.starts_with("  2) "))
        .collect();
    assert!(lines[0].contains("edge-02") && !lines[0].contains("never connected"));
    assert!(lines[1].contains(DEFAULT_NAME) && lines[1].contains("never connected"));
    // The slot name appears once on the connected line, through the service id, not twice.
    assert_eq!(
        lines[0].matches("scanopy-daemon-2").count(),
        1,
        "{}",
        lines[0]
    );
}

#[test]
fn a_selector_or_the_only_install_is_the_target() {
    let installed = [
        installed_entry(DEFAULT_NAME, Some("edge-01")),
        installed_entry("scanopy-daemon-2", Some("edge-02")),
    ];
    let id = installed[1].daemon_id.unwrap().to_string();

    assert_eq!(installed_target(&installed, Some(&id)).unwrap(), 1);
    assert_eq!(installed_target(&installed[..1], None).unwrap(), 0);
}

#[test]
fn an_unclear_target_is_refused_and_lists_what_is_installed() {
    let installed = [
        installed_entry(DEFAULT_NAME, Some("edge-01")),
        installed_entry("scanopy-daemon-2", Some("edge-02")),
    ];

    for selector in [Some("edge-99"), None] {
        let error = installed_target(&installed, selector)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("edge-01") && error.contains("scanopy-daemon-2"),
            "{selector:?}: {error}"
        );
    }
    assert!(installed_target(&[], None).is_err());
}

#[test]
fn retired_binaries_are_swept_and_nothing_else_is() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join(BINARY_FILE_NAME);
    let retired = retired_binary_path(&bin);
    // The single retired name older installers used, a uniquely named retirement, and files the
    // sweep must leave alone.
    let legacy_retired = bin.with_extension("old");
    let unrelated = dir.path().join("other-tool.old");
    for path in [&bin, &retired, &legacy_retired, &unrelated] {
        std::fs::write(path, b"x").unwrap();
    }

    assert!(remove_retired_binaries(&bin).is_empty());

    assert!(bin.exists() && unrelated.exists());
    assert!(!retired.exists() && !legacy_retired.exists());
}

#[test]
fn only_another_daemons_key_replaces_the_installed_daemon() {
    let id = Uuid::new_v4();
    let holding = |key: Option<&str>| Installed {
        slot: DEFAULT_NAME.to_string(),
        config_path: PathBuf::new(),
        name: Some("edge".to_string()),
        daemon_id: Some(id),
        api_key: key.map(str::to_string),
        daemon_port: AppConfig::default().daemon_port,
        mode: None,
        server_url: None,
    };
    assert!(holding(Some("old")).is_replaced_by(None, Some("new")));
    assert!(holding(Some("old")).is_replaced_by(Some("edge"), Some("new")));
    assert!(holding(None).is_replaced_by(None, Some("new")));
    assert!(!holding(Some("same")).is_replaced_by(None, Some("same")));
    assert!(!holding(Some("old")).is_replaced_by(None, None));
    // The command that changes a daemon's key names it by id.
    assert!(!holding(Some("old")).is_replaced_by(Some(&id.to_string()), Some("new")));
}

#[test]
fn a_replaced_daemon_forgets_the_identity_the_server_gave_it() {
    let mut config = AppConfig::default();
    config.id = Uuid::new_v4();
    config.site_id = Some(Uuid::new_v4());
    config.name = "scanopy-daemon-a".to_string();
    config.host_id = Some(Uuid::new_v4());
    config.user_id = Some(Uuid::new_v4());
    config.last_heartbeat = Some(crate::server::shared::clock::now());
    config.has_self_reported = true;
    config.daemon_port = 60099;

    config.forget_server_identity(&DaemonArgs::default());

    assert!(config.id.is_nil());
    assert_eq!(config.site_id, None);
    assert_eq!(config.name, AppConfig::default().name);
    assert_eq!(config.host_id, None);
    assert_eq!(config.user_id, None);
    assert_eq!(config.last_heartbeat, None);
    assert!(!config.has_self_reported);
    // Settings of the slot are not identity and stay.
    assert_eq!(config.daemon_port, 60099);
}

#[test]
fn a_replaced_daemon_keeps_identity_the_install_command_set() {
    let site_id = Uuid::new_v4();
    let user_id = Uuid::new_v4();
    let mut config = AppConfig::default();
    config.id = Uuid::new_v4();
    config.site_id = Some(site_id);
    config.name = "named-by-command".to_string();
    config.user_id = Some(user_id);
    let args = DaemonArgs {
        site_id: Some(site_id.to_string()),
        name: Some("named-by-command".to_string()),
        user_id: Some(user_id),
        ..DaemonArgs::default()
    };

    config.forget_server_identity(&args);

    assert!(config.id.is_nil());
    assert_eq!(config.site_id, Some(site_id));
    assert_eq!(config.name, "named-by-command");
    assert_eq!(config.user_id, Some(user_id));
}

/// The server's integrated daemon is the one on the port its settings dial, whatever slot the
/// install landed in and whatever the server renamed it to. A daemon installed separately on
/// another port is left alone, and a server without an integrated daemon has none.
#[test]
fn the_integrated_daemon_is_found_by_the_servers_daemon_port() {
    let on_port = |slot: &str, port: u16| Installed {
        daemon_port: port,
        ..installed_entry(slot, Some("Scanopy Integrated Daemon"))
    };
    let installed = || vec![on_port("scanopy-daemon", 60073), on_port("office", 60074)];
    let found =
        |env: &str| integrated_daemon_among(&SettingsFile::parse(env), installed()).map(|i| i.slot);
    let with_daemon = "SCANOPY_PUBLIC_URL=http://scanopy.lan\nSCANOPY_INTEGRATED_DAEMON_URL=\"http://127.0.0.1:60073\"\n";
    assert_eq!(found(with_daemon).as_deref(), Some("scanopy-daemon"));

    let other_port = "SCANOPY_INTEGRATED_DAEMON_URL=http://127.0.0.1:60074\n";
    assert_eq!(found(other_port).as_deref(), Some("office"));

    let without = "SCANOPY_PUBLIC_URL=http://scanopy.lan\n";
    assert_eq!(found(without), None);
}

/// A config that predates the port field listens on the default port, so another daemon and the
/// server's own stay off it.
#[test]
fn a_config_without_a_port_claims_the_default_port() {
    let base = tempfile::tempdir().unwrap();
    std::fs::write(base.path().join("config.json"), r#"{"name":"edge"}"#).unwrap();
    let installed = installed_in(base.path());
    let default_port = AppConfig::default().daemon_port;
    assert!(port_conflict(&installed, "scanopy-daemon-2", default_port).is_some());
}

/// A re-run of the server install passes `--instance scanopy-integrated-daemon`, which the
/// integrated daemon no longer matches once the server has renamed it. The re-run updates the
/// daemon the server's settings name, whether it still has the address the install gave it or the
/// public one a reconfigure gave it. A daemon of another server on the same port stays as it is, and
/// the integrated daemon gets its own slot.
#[test]
fn a_rerun_of_the_server_install_updates_its_integrated_daemon() {
    const LOCAL: &str = "http://127.0.0.1:60072";
    let env = "SCANOPY_PUBLIC_URL=\"https://scanopy.lan/\"\nSCANOPY_INTEGRATED_DAEMON_URL=http://127.0.0.1:60073\n";
    let env = SettingsFile::parse(env);
    let resolve = |server_url: &str, env: Option<&SettingsFile>| {
        let installed = [
            Installed {
                daemon_port: 60073,
                server_url: Some(server_url.to_string()),
                ..installed_entry(DEFAULT_NAME, Some("Scanopy Integrated Daemon"))
            },
            installed_entry("office", Some("Office")),
        ];
        let selector = install_selector(
            INTEGRATED_DAEMON_SELECTOR.to_string(),
            &installed,
            env,
            Some(LOCAL),
        );
        let name = Some(INTEGRATED_DAEMON_SELECTOR);
        resolve_install_target(&installed, Some(&selector), name, None).unwrap()
    };
    let existing = Resolution::Resolved(SlotTarget::Existing(0));
    let new = Resolution::Resolved(SlotTarget::New("scanopy-daemon-2".to_string()));

    assert_eq!(resolve(LOCAL, Some(&env)), existing);
    for public in ["https://scanopy.lan", "https://Scanopy.lan:443/"] {
        assert_eq!(resolve(public, Some(&env)), existing, "{public}");
    }
    assert_eq!(resolve("https://app.scanopy.net", Some(&env)), new);
    assert_eq!(resolve(LOCAL, None), new);
}

/// Install reports are paused: neither a DaemonPoll command (which names its server) nor a
/// ServerPoll one (which offers its reports on the daemon's port) gets anything to report through.
#[test]
fn no_install_command_reports_progress_while_reports_are_paused() {
    use crate::daemon::shared::config::InstallArgs;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: InstallArgs,
    }
    let daemon_poll = [
        "scanopy-daemon",
        "--server-url",
        "https://scanopy.example.com",
        "--daemon-api-key",
        "key",
    ];
    let server_poll = [
        "scanopy-daemon",
        "--mode",
        "server_poll",
        "--daemon-port",
        "60073",
        "--daemon-api-key",
        "key",
    ];
    for line in [&daemon_poll[..], &server_poll[..]] {
        let args = Cli::try_parse_from(line).unwrap().args;
        assert!(install::DaemonInstall::new(args, None).reporter().is_none());
    }
}

/// Another account that can write to the program's folder leaves something where the copy is
/// staged. The install replaces it: a link's target keeps its content, and a pipe blocks nothing.
#[cfg(unix)]
#[test]
fn placing_a_program_never_writes_through_a_planted_file() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    std::fs::write(path("src"), "program").unwrap();
    std::fs::write(path("target"), "keep").unwrap();
    std::fs::set_permissions(path("target"), std::fs::Permissions::from_mode(0o600)).unwrap();

    let link = || symlink(path("target"), path("scanopy.new")).unwrap();
    let pipe = || {
        let made = std::process::Command::new("mkfifo")
            .arg(path("scanopy.new"))
            .status();
        assert!(made.unwrap().success());
    };
    for plant in [&link as &dyn Fn(), &pipe] {
        plant();
        place_binary_from(&path("src"), &path("scanopy")).unwrap();
        let placed = std::fs::symlink_metadata(path("scanopy")).unwrap();
        assert!(placed.is_file());
        assert_eq!(placed.permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::read(path("scanopy")).unwrap(), b"program");
    }
    assert_eq!(std::fs::read(path("target")).unwrap(), b"keep");
    let mode = std::fs::metadata(path("target"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}
