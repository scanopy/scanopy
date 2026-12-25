use super::own_files::delete_files_command;
use super::stacks::{ComposeStackHere, Container, inspected, servers_among};
use super::windows::check_new_cluster;
use super::*;
use crate::server::license::install_artifacts::{
    COMPOSE_FILE, InstallMethod, ServerInstallSettings,
};

const DAEMON_FILE: &str = "daemon-bundle/scanopy-daemon-linux-amd64";

/// What the install scripts and `scanopy server download` of v0.20.6 and v0.20.7 write in a Compose
/// server's folder.
const EARLIER_COMPOSE: &[&str] = &[
    COMPOSE_FILE,
    ".env",
    "scanopy",
    "scanopy-images.tar",
    "settings.json",
    "license.key",
    DAEMON_FILE,
    "daemon-bundle/version",
];
/// What they write in a binary server's download.
const EARLIER_BINARY: &[&str] = &[
    "scanopy",
    "scanopy-server",
    "scanopy-daemon",
    "postgresql.tar",
    "settings.json",
    "license.key",
    DAEMON_FILE,
    "daemon-bundle/version",
];
/// What this release adds to them, besides the assets it names itself: earlier settings, and what an
/// install or a download that stopped partway leaves.
const COMPOSE_NOW: &[&str] = &[
    COMPOSE_FILE,
    "docker-compose.commercial.yml.new",
    ".env",
    ".env.20261223-101500",
    ".env.scanopy-new.a1B2c3",
    "scanopy",
    "scanopy-linux-amd64.part",
    "settings.json",
    "license.key",
    "daemon-bundle/scanopy-daemon-windows-amd64.msi.part",
];
const WINDOWS_DOWNLOAD: &[&str] = &[
    "scanopy.exe",
    "scanopy-server-windows-amd64.exe",
    "postgresql-installer.exe",
    "settings.json",
    "license.key",
    "daemon-bundle/scanopy-daemon-windows-amd64.exe",
];
/// Files a user can have in the same folders.
const THEIRS: &[&str] = &[
    "notes.txt",
    ".env.backup",
    ".env.sample",
    "override.yml",
    "scanopy-server.0.20.6.old",
    "daemon-bundle/readme.txt",
    "data/photo.jpg",
    "other/file",
];

fn text_of(name: &str) -> &str {
    match name {
        "settings.json" => {
            r#"{"air_gapped":true,"os":"linux","distro":"debian12","arch":"amd64","public_url":null}"#
        }
        "license.key" => "eyJhbGciOiJFZERTQSJ9.e30.x\n",
        name if name.starts_with(".env") || name.starts_with("server.env") => {
            "SCANOPY_LICENSE_KEY=eyJ\nPOSTGRES_PASSWORD=abc\n"
        }
        _ => "x",
    }
}

fn fill<'a>(folder: &Path, names: impl IntoIterator<Item = &'a str>) {
    for name in names {
        let file = folder.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text_of(name)).unwrap();
    }
}

/// Every file under `folder`, by its path in it.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    walkdir::WalkDir::new(folder)
        .into_iter()
        .flatten()
        .filter(|entry| !entry.file_type().is_dir())
        .map(|entry| entry.into_path())
        .collect()
}

/// `uninstall` deletes `ours` and nothing of `theirs`. The folder goes with the last file.
fn deletes_only(ours: &[&str], theirs: &[&str], uninstall: impl Fn(&Path)) {
    for theirs in [theirs, &[]] {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("its folder");
        fill(&folder, ours.iter().chain(theirs).copied());
        uninstall(&folder);
        for name in theirs {
            assert!(folder.join(name).exists(), "{name} is gone");
        }
        for name in ours {
            assert!(!folder.join(name).exists(), "{name} stayed");
        }
        assert_eq!(folder.exists(), !theirs.is_empty());
    }
}

fn delete(own: &OwnFiles) -> Tally {
    let mut tally = Tally::default();
    own.delete(&mut tally);
    own.delete_empty_folders();
    tally
}

fn stack_in(folder: &Path, project: &str) -> ComposeServer {
    ComposeServer::find(ComposeStackHere {
        project: project.to_string(),
        config_files: vec![folder.join(COMPOSE_FILE)],
        folder: Some(folder.to_path_buf()),
        containers: vec![format!("{project}-server-1")],
        volumes: vec![format!("{project}_postgres_data")],
        ..Default::default()
    })
    .unwrap()
}

/// This release's assets of an air-gapped download, with `names`.
fn with_assets(names: &[&str], method: InstallMethod) -> Vec<String> {
    let settings = ServerInstallSettings {
        air_gapped: true,
        ..Default::default()
    };
    let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    names.extend(settings.air_gapped_assets(method));
    names
}

/// The folder of a Compose server can be one the user keeps other files in.
#[test]
fn a_compose_purge_deletes_every_releases_files_and_keeps_the_users() {
    let now = with_assets(COMPOSE_NOW, InstallMethod::Compose);
    let now: Vec<&str> = now.iter().map(String::as_str).collect();
    for ours in [EARLIER_COMPOSE, &now] {
        deletes_only(ours, THEIRS, |folder| {
            std::fs::create_dir_all(folder.join("data")).unwrap();
            let stack = stack_in(folder, "scanopy");
            let mut tally = Tally::default();
            compose::remove(
                &mut tally,
                true,
                std::slice::from_ref(&stack),
                |_, _| Ok(()),
            );
            stack.own.delete_empty_folders();
            tally.finish().unwrap();
        });
    }
}

/// The command a plain uninstall prints, run as printed. `sudo` and `docker` are stand-ins, and
/// `rmdir` one that takes GNU's flag, which macOS lacks.
#[cfg(unix)]
#[test]
fn the_printed_command_deletes_the_same_files() {
    use std::os::unix::fs::PermissionsExt;
    let bin = tempfile::tempdir().unwrap();
    let calls = bin.path().join("calls");
    for (name, script) in [
        ("sudo", "exec \"$@\"".to_string()),
        ("docker", format!("echo \"$@\" >> '{}'", calls.display())),
        (
            "rmdir",
            "shift; for d in \"$@\"; do /bin/rmdir \"$d\" 2>/dev/null || [ -d \"$d\" ] || exit 1; done"
                .to_string(),
        ),
    ] {
        let file = bin.path().join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[allow(clippy::disallowed_methods, reason = "A variable of the host")]
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap()
    );
    deletes_only(EARLIER_COMPOSE, THEIRS, |folder| {
        std::fs::create_dir_all(folder.join("data")).unwrap();
        let status = std::process::Command::new("bash")
            .args(["-c", &stack_in(folder, "scanopy").delete_command()])
            .env("PATH", &path)
            .status()
            .unwrap();
        assert!(status.success());
        let docker = std::fs::read_to_string(&calls).unwrap();
        assert!(
            docker
                .trim_end()
                .ends_with("volume rm scanopy_postgres_data"),
            "{docker}"
        );
    });
}

/// A binary server's download holds the license key too.
#[test]
fn a_purge_deletes_a_copied_download_and_keeps_the_users_files() {
    let now = with_assets(
        &["scanopy", "settings.json", "license.key", DAEMON_FILE],
        InstallMethod::Binary,
    );
    let now: Vec<&str> = now.iter().map(String::as_str).collect();
    for ours in [EARLIER_BINARY, &now, WINDOWS_DOWNLOAD] {
        deletes_only(ours, THEIRS, |folder| {
            let searched =
                Searched::find(&[folder.to_path_buf()], &[], |_| Ok(Vec::new())).unwrap();
            assert!(searched.stacks.is_empty());
            delete(&searched.downloads[0]).finish().unwrap();
        });
    }
}

/// Another program can have files of the same names.
#[test]
fn another_programs_settings_and_key_are_no_download() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.json"), r#"{"theme":"dark"}"#).unwrap();
    std::fs::write(dir.path().join("license.key"), "ABCD-1234").unwrap();
    std::fs::write(dir.path().join("scanopy"), "x").unwrap();
    assert!(download_files(dir.path()).unwrap().paths.is_empty());
}

/// `/opt/scanopy` can hold a Compose server, whose daemon files and settings a binary uninstall
/// leaves. `/etc/scanopy` holds a daemon's config and the files credentials are read from.
#[test]
fn a_linux_uninstall_keeps_what_others_put_in_its_folders() {
    let find =
        |program: &Path, settings: &Path| LinuxInstall::find(program, settings, &[]).unwrap();
    let none = tempfile::tempdir().unwrap();
    let compose = [
        COMPOSE_FILE,
        ".env",
        DAEMON_FILE,
        "scanopy-server.0.20.6.old",
    ];
    let program = ["scanopy-server", "scanopy-server.new"];
    deletes_only(&program, &compose, |folder| {
        delete(find(folder, none.path()).files()[0]);
    });
    deletes_only(&["scanopy-server", DAEMON_FILE], &[".env"], |folder| {
        delete(find(folder, none.path()).files()[0]);
    });
    deletes_only(
        &[
            "server.env",
            "server.env.20261223-101500",
            "server.env.scanopy-new.a1B2c3",
        ],
        &["daemon/config.json", "snmpv3-priv", "server.env.backup"],
        |folder| {
            delete(find(none.path(), folder).files()[1]);
        },
    );
}

/// A setup that failed leaves no password to ask PostgreSQL with. The PostgreSQL in its folder can be
/// the user's own, so the purge goes on only for a cluster nobody added anything to.
#[test]
fn a_purge_after_a_failed_setup_removes_only_a_new_postgresql() {
    let cluster = |files: &[&str]| {
        let data = tempfile::tempdir().unwrap();
        for file in files {
            let file = data.path().join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, b"x").unwrap();
        }
        data
    };
    let new = ["base/1/1259", "base/4/1259_fsm", "base/5/PG_VERSION"];
    let removable = |more: &[&str]| {
        let data = cluster(&[&new[..], more].concat());
        check_new_cluster(data.path()).is_ok()
    };
    assert!(removable(&[]), "new cluster");
    assert!(!removable(&["base/16388/1259"]), "one more database");
    assert!(!removable(&["base/5/16390_fsm"]), "a table in postgres");
    assert!(
        check_new_cluster(cluster(&[]).path()).is_ok(),
        "no cluster yet"
    );
    // `base` is a file, so it can't be listed.
    assert!(
        check_new_cluster(cluster(&["base"]).path()).is_err(),
        "unreadable"
    );
}

/// `%ProgramData%\Scanopy` holds a daemon's config and log and credential files too.
#[test]
fn a_windows_uninstall_keeps_what_others_put_in_the_data_folder() {
    deletes_only(
        &[
            "server.env",
            "server.env.new",
            "server.env.20261223-101500",
            "server.log",
            "postgresql-setup",
            DAEMON_FILE,
        ],
        &["daemon/config.json", "scanopy-daemon.log", "snmpv3-priv"],
        |folder| {
            let install = WindowsInstall::in_folder(folder).unwrap();
            let mut tally = Tally::default();
            install.remove_data(&mut tally, true, |_, _, _, _| Ok(()));
            install.data.delete_empty_folders();
        },
    );
}

/// The prompt and `--yes` show one list, and nothing goes that isn't on it.
#[test]
fn a_purge_lists_every_file_it_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let folder = |name: &str| dir.path().join(name);
    fill(
        &folder("compose"),
        EARLIER_COMPOSE.iter().chain(THEIRS).copied(),
    );
    fill(
        &folder("copied"),
        EARLIER_BINARY.iter().chain(THEIRS).copied(),
    );
    fill(&folder("opt"), ["scanopy-server", DAEMON_FILE, "notes.txt"]);
    fill(
        &folder("etc"),
        ["server.env", "server.env.20261223-101500", "key"],
    );
    let folders = [folder("compose"), folder("copied")];
    let searched = Searched::find(&folders, &[], |_| Ok(Vec::new())).unwrap();
    assert_eq!((searched.stacks.len(), searched.downloads.len()), (1, 1));
    let plan = Plan {
        daemon: None,
        stacks: Vec::new(),
        host: HostInstall::Linux(LinuxInstall::find(&folder("opt"), &folder("etc"), &[]).unwrap()),
        searched,
    };
    let list = [plan.purge_list(), plan.searched.purge_list()].concat();
    let before = files_in(dir.path());
    plan.run(true, true).unwrap().finish().unwrap();
    let after = files_in(dir.path());
    for file in before {
        let listed = list.contains(&file.display().to_string());
        assert_eq!(listed, !after.contains(&file), "{}", file.display());
    }
    // An earlier release's install didn't record that it created the database, so it stays.
    assert_eq!(plan.keep_list().len(), 1);
}

/// Two projects can run from one folder. No file goes while either still needs it.
#[test]
fn the_files_stay_until_every_stack_in_the_folder_is_down() {
    for second_fails in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("scanopy");
        fill(&folder, EARLIER_COMPOSE.iter().copied());
        let stacks = [stack_in(&folder, "a"), stack_in(&folder, "b")];
        let mut tally = Tally::default();
        compose::remove(&mut tally, true, &stacks, |stack, _| {
            assert!(folder.join(COMPOSE_FILE).exists());
            assert!(folder.join(".env").exists());
            if second_fails && stack.compose.project == "b" {
                anyhow::bail!("b is still up");
            }
            Ok(())
        });
        assert_eq!(folder.join(".env").exists(), second_fails);
        assert_eq!(folder.join(COMPOSE_FILE).exists(), second_fails);
        assert_eq!(tally.finish().is_err(), second_fails);
    }
}

/// One `.env` can serve another project's compose file in the same folder.
#[test]
fn settings_shared_with_another_project_stay() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("services");
    fill(&folder, [COMPOSE_FILE, ".env"]);
    let env = "SCANOPY_LICENSE_KEY=eyJ\nPOSTGRES_PASSWORD=abc\nGRAFANA_PORT=3000\n";
    std::fs::write(folder.join(".env"), env).unwrap();
    let stack = stack_in(&folder, "scanopy");
    assert_eq!(stack.shared_env, Some(folder.join(".env")));
    delete(&stack.own);
    assert!(!folder.join(COMPOSE_FILE).exists());
    assert!(folder.join(".env").exists());
    // Without its containers it isn't taken for a server either.
    assert!(
        ComposeServer::left_in(&folder, |_| Ok(Vec::new()))
            .unwrap()
            .is_none()
    );
}

/// An install that stopped before it moved its settings into place, or a purge that stopped partway,
/// leaves only copies. They hold the key and the password.
#[test]
fn copies_without_the_settings_file_are_found() {
    for copy in [
        "server.env.scanopy-new.a1B2c3",
        "server.env.20261223-101500",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("etc");
        std::fs::create_dir(&folder).unwrap();
        let env = format!(
            "SCANOPY_DATABASE_URL=postgresql://scanopy:abc@localhost:5432/scanopy\n{CREATED_DATABASE}\n"
        );
        std::fs::write(folder.join(copy), env).unwrap();
        let linux = LinuxInstall::find(&dir.path().join("opt"), &folder, &[]).unwrap();
        assert!(linux.is_here());
        assert!(linux.kept_database().is_none(), "the database goes too");
        let windows = WindowsInstall::in_folder(&folder).unwrap();
        assert!(windows.is_here());
        windows.remove_data(&mut Tally::default(), true, |_, _, _, _| Ok(()));
        assert!(!folder.join(copy).exists());
    }
}

/// The settings say that the install created the database, so a second run needs them.
#[test]
fn settings_stay_while_the_database_does() {
    let dir = tempfile::tempdir().unwrap();
    let env = format!(
        "SCANOPY_DATABASE_URL=postgresql://scanopy:abc@localhost:5432/scanopy\n{CREATED_DATABASE}\n"
    );
    let file = dir.path().join("server.env");
    std::fs::write(&file, env).unwrap();
    let none = dir.path().join("none");
    let linux = LinuxInstall::find(&none, dir.path(), &[]).unwrap();
    let mut tally = Tally::default();
    linux.remove_data(&mut tally, true, || anyhow::bail!("PostgreSQL is stopped"));
    let windows = WindowsInstall::in_folder(dir.path()).unwrap();
    windows.remove_data(&mut tally, true, |_, _, _, _| {
        anyhow::bail!("PostgreSQL is stopped")
    });
    assert!(file.exists());
    // The error names the file, for a host whose PostgreSQL is gone for good.
    let error = tally.finish().unwrap_err().to_string();
    assert!(error.contains(&delete_files_command([&file])), "{error}");
    linux.remove_data(&mut Tally::default(), true, || Ok(()));
    assert!(!file.exists());
}

/// A deletion that fails doesn't stop the rest. The error's command deletes what is left, and so does
/// a second run, which has no containers to find the server by.
#[cfg(unix)]
#[test]
fn a_purge_that_stops_partway_can_be_finished() {
    use std::os::unix::fs::PermissionsExt;
    let lock = |folder: &Path, mode| {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("scanopy");
    let bundle = folder.join("daemon-bundle");
    let purge = |stacks: &[ComposeServer]| {
        let mut tally = Tally::default();
        compose::remove(&mut tally, true, stacks, |_, _| Ok(()));
        tally.finish()
    };

    fill(&folder, EARLIER_COMPOSE.iter().copied());
    lock(&bundle, 0o555);
    if std::fs::write(bundle.join("probe"), "x").is_ok() {
        return; // Root writes anywhere.
    }
    let error = purge(&[stack_in(&folder, "scanopy")])
        .unwrap_err()
        .to_string();
    assert!(!folder.join(".env").exists() && !folder.join("license.key").exists());
    assert!(folder.join(DAEMON_FILE).exists());
    lock(&bundle, 0o755);
    for command in error.lines().filter_map(|l| l.trim().strip_prefix("sudo ")) {
        let run = std::process::Command::new("bash")
            .args(["-c", command])
            .status();
        assert!(run.unwrap().success(), "{command}");
    }
    assert!(files_in(&folder).is_empty());

    fill(&folder, EARLIER_COMPOSE.iter().copied());
    lock(&folder, 0o555);
    assert!(purge(&[stack_in(&folder, "scanopy")]).is_err());
    lock(&folder, 0o755);
    assert!(folder.join(".env").exists());
    let left = ComposeServer::left_in(&folder, |_| Ok(Vec::new()))
        .unwrap()
        .unwrap();
    purge(&[left]).unwrap();
    assert!(files_in(&folder).is_empty());
}

/// An administrator can keep the folder, or the settings, somewhere else behind a link.
#[cfg(unix)]
#[test]
fn links_go_and_what_they_point_at_stays() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let (disk, link) = (dir.path().join("disk"), dir.path().join("opt"));
    fill(&disk, ["scanopy-server", DAEMON_FILE]);
    symlink(&disk, &link).unwrap();
    let install = LinuxInstall::find(&link, &dir.path().join("none"), &[]).unwrap();
    delete(install.files()[0]).finish().unwrap();
    assert!(link.is_symlink() && disk.is_dir());
    assert!(files_in(&disk).is_empty());

    let folder = dir.path().join("scanopy");
    fill(&folder, [COMPOSE_FILE]);
    fill(&disk, [".env", DAEMON_FILE]);
    symlink(disk.join(".env"), folder.join(".env")).unwrap();
    symlink(disk.join("daemon-bundle"), folder.join("daemon-bundle")).unwrap();
    delete(&stack_in(&folder, "scanopy").own).finish().unwrap();
    assert!(!folder.exists());
    assert!(disk.join(".env").exists() && disk.join(DAEMON_FILE).exists());
}

/// Needs an administrator, as a CI runner is.
#[cfg(windows)]
#[test]
fn settings_another_account_can_change_stop_the_uninstall() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Scanopy");
    assert!(WindowsInstall::find(&data).unwrap().data.paths.is_empty());
    assert!(!data.exists());

    std::fs::create_dir(&data).unwrap();
    let file = data.join("server.env");
    std::fs::write(&file, "A=b").unwrap();
    assert_eq!(
        WindowsInstall::find(&data).unwrap().data.paths,
        [file.clone()]
    );

    let given = std::process::Command::new("icacls")
        .arg(&file)
        .args(["/grant", "*S-1-1-0:F"])
        .output()
        .unwrap();
    assert!(given.status.success());
    assert!(WindowsInstall::find(&data).is_err());
}

/// Without its settings, a purge would keep the database and still delete the folder.
#[test]
fn unreadable_settings_stop_the_uninstall() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Scanopy");
    std::fs::create_dir(&data).unwrap();
    std::fs::write(data.join("server.env"), [0xff, 0xfe]).unwrap();
    assert!(WindowsInstall::find(&data).is_err());
}

fn container(name: &str, labels: &[(&str, &str)], volumes: &[&str]) -> Container {
    let label =
        |(name, value): &(&str, &str)| (format!("com.docker.compose.{name}"), value.to_string());
    Container {
        name: name.to_string(),
        labels: labels.iter().map(label).collect(),
        licensed: false,
        volumes: volumes.iter().map(|volume| volume.to_string()).collect(),
    }
}

/// Another stack can have the server's project name. Its files, containers and volumes aren't the
/// server's, and an override the server was started with is.
#[test]
fn only_the_servers_own_containers_make_its_stack() {
    let own = format!("/opt/scanopy/{COMPOSE_FILE}");
    let with_override = format!("{own},/opt/scanopy/override.yml");
    let project = ("project", "scanopy");
    let files = "project.config_files";
    let similar = format!("/srv/media/compose.yml,/srv/media/{COMPOSE_FILE}.bak");
    let containers = [
        container(
            "scanopy-app-1",
            &[project, (files, "/srv/other/docker-compose.yml")],
            &["scanopy_app"],
        ),
        container(
            "scanopy-postgres-1",
            &[project, (files, &own)],
            &["scanopy_postgres_data"],
        ),
        container(
            "scanopy-server-1",
            &[project, (files, &with_override)],
            &["scanopy_extra", "shared"],
        ),
        container(
            "media-app-1",
            &[("project", "media"), (files, &similar)],
            &[],
        ),
    ];
    let volumes = [
        ("scanopy_app", "scanopy"),
        ("scanopy_extra", "scanopy"),
        ("scanopy_postgres_data", "scanopy"),
        ("shared", ""),
    ]
    .map(|(name, project)| (name.to_string(), project.to_string()));
    let expected = ComposeStackHere {
        project: "scanopy".to_string(),
        config_files: vec![own.into(), "/opt/scanopy/override.yml".into()],
        folder: Some("/opt/scanopy".into()),
        containers: vec!["scanopy-postgres-1".into(), "scanopy-server-1".into()],
        volumes: vec!["scanopy_extra".into(), "scanopy_postgres_data".into()],
        used_by: Vec::new(),
    };
    assert_eq!(servers_among(&containers, &volumes), [expected]);
}

/// A container of any other program can end while Docker is asked about all of them.
#[test]
fn a_container_that_ended_meanwhile_hides_no_server() {
    let file = format!("/opt/scanopy/{COMPOSE_FILE}");
    let server = serde_json::json!([{
        "Name": "/scanopy-server-1",
        "Config": { "Env": null, "Labels": {
            "com.docker.compose.project": "scanopy",
            "com.docker.compose.project.config_files": file,
        } },
        "Mounts": [{ "Type": "bind", "Source": "/opt/scanopy/data" }],
    }]);
    let gone = "Error response from daemon: No such container: 0a1b2c\n";
    let containers = inspected(false, &server.to_string(), gone).unwrap();
    assert_eq!(servers_among(&containers, &[]).len(), 1);
}

/// "Nothing found" is only said when Docker answered.
#[test]
fn a_docker_that_cannot_answer_is_an_error() {
    let unreachable = "failed to connect to the docker API at unix:///var/run/docker.sock";
    let gone = "Error response from daemon: No such container: 0a1b2c";
    for (success, stdout, stderr) in [
        (false, "[]", unreachable.to_string()),
        (false, "[]", format!("{gone}\n{unreachable}")),
        (false, "[]", String::new()),
        (true, "not JSON", String::new()),
    ] {
        assert!(inspected(success, stdout, &stderr).is_err(), "{stderr}");
    }
}

/// A second stack's database can be the volume of the server's.
#[test]
fn a_purge_stops_when_another_container_uses_the_database() {
    let own = format!("/opt/scanopy/{COMPOSE_FILE}");
    let labels = |file| [("project", "scanopy"), ("project.config_files", file)];
    let database = "scanopy_postgres_data";
    let containers = [
        container("scanopy-server-1", &labels(own.as_str()), &[]),
        container(
            "other-db",
            &labels("/srv/other/docker-compose.yml"),
            &[database],
        ),
    ];
    let volumes = [(database.to_string(), "scanopy".to_string())];
    let none = Path::new("/nonexistent");
    let plan = Plan {
        daemon: None,
        stacks: servers_among(&containers, &volumes)
            .into_iter()
            .map(|stack| ComposeServer::find(stack).unwrap())
            .collect(),
        host: HostInstall::Linux(LinuxInstall::find(none, none, &[]).unwrap()),
        searched: Searched::default(),
    };
    let problem = plan.check_volumes_unused().unwrap_err().to_string();
    assert!(
        problem.contains("other-db") && problem.contains(database),
        "{problem}"
    );
}

/// Containers that don't name their compose file are the server's when their project's server has a
/// license key. A Community server has none.
#[test]
fn a_server_is_found_without_the_name_of_its_compose_file() {
    let part = |service, licensed| Container {
        licensed,
        ..container(
            &format!("own-{service}-1"),
            &[("project", "own"), ("service", service)],
            &[],
        )
    };
    let stack = |licensed| {
        [
            part("postgres", false),
            part("server", licensed),
            part("cache", false),
        ]
    };
    let found = servers_among(&stack(true), &[]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].containers, ["own-postgres-1", "own-server-1"]);
    // `docker compose down` passes over containers without its labels and still succeeds.
    let command = ComposeServer::find(found[0].clone())
        .unwrap()
        .delete_command();
    assert!(
        command.contains("docker rm own-postgres-1 own-server-1"),
        "{command}"
    );
    assert!(
        ComposeServer::find(found[0].clone())
            .unwrap()
            .own
            .paths
            .is_empty()
    );
    assert!(servers_among(&stack(false), &[]).is_empty());
}

/// Without the compose file, `docker compose` can't tell the server from another stack with its
/// project name, so the command names the server's containers and its database.
#[test]
fn without_the_compose_file_the_command_names_what_it_removes() {
    let dir = tempfile::tempdir().unwrap();
    fill(dir.path(), [COMPOSE_FILE, ".env"]);
    assert!(
        stack_in(dir.path(), "own")
            .delete_command()
            .contains("docker compose")
    );
    std::fs::remove_file(dir.path().join(COMPOSE_FILE)).unwrap();
    let command = stack_in(dir.path(), "own").delete_command();
    assert!(!command.contains("docker compose"), "{command}");
    for named in ["own-server-1", "own_postgres_data", ".env"] {
        assert!(command.contains(named), "{command}");
    }
}

/// `--purge` drops only the database the install says it created. A database the user named is
/// theirs, even one that looks the same.
#[test]
fn purge_drops_only_the_database_the_install_created() {
    let own = "SCANOPY_DATABASE_URL=postgresql://scanopy:abc123@localhost:5432/scanopy\n";
    let moved = "SCANOPY_DATABASE_URL=postgresql://scanopy:abc123@db.internal:5432/scanopy\n";
    assert!(created_by_install(&format!("{own}{CREATED_DATABASE}\n")));
    assert!(!created_by_install(own));
    // Edited to another database since.
    assert!(!created_by_install(&format!("{moved}{CREATED_DATABASE}\n")));
}

/// The Proxmox helper script registers its server under the same service name.
#[test]
fn a_service_someone_else_set_up_stops_the_uninstall() {
    let unit = Path::new("/etc/systemd/system/scanopy-server.service");
    let owner = |program: &str| {
        let text = format!("[Service]\nUser=scanopy\nExecStart={program}\n");
        linux::other_owner(&text, unit)
    };
    let ours = server_service().bin_path;
    assert!(owner(&ours.display().to_string()).is_none());
    for (command, program) in [
        ("/usr/bin/scanopy-server", "/usr/bin/scanopy-server"),
        ("/srv/scanopy/server --port 80", "/srv/scanopy/server"),
    ] {
        let problem = owner(command).unwrap();
        for named in [SERVICE_ID, &unit.display().to_string(), program] {
            assert!(problem.contains(named), "{problem}");
        }
    }
}

/// A license key in a folder's settings doesn't show that a server ran there. With --yes nobody
/// reads the list, so what is in the folder stays.
#[test]
fn files_found_only_by_searching_need_a_yes() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("scanopy");
    let copied = dir.path().join("copied");
    let none = dir.path().join("none");
    fill(&folder, [COMPOSE_FILE, ".env"]);
    fill(&copied, EARLIER_BINARY.iter().copied());
    let before = files_in(dir.path());
    let folders = [folder.clone(), copied.clone()];
    let plan = Plan {
        daemon: None,
        stacks: Vec::new(),
        host: HostInstall::Linux(LinuxInstall::find(&none, &none, &[]).unwrap()),
        searched: Searched::find(&folders, &[], |_| Ok(Vec::new())).unwrap(),
    };
    let list = plan.searched.purge_list();
    assert!(
        before
            .iter()
            .all(|file| list.contains(&file.display().to_string()))
    );
    assert!(plan.purge_list().is_empty());

    plan.run(true, false).unwrap().finish().unwrap();
    assert_eq!(files_in(dir.path()), before);
    let named: Vec<&Path> = plan
        .searched
        .commands()
        .into_iter()
        .map(|(f, _)| f)
        .collect();
    assert_eq!(named, [folder.as_path(), copied.as_path()]);

    plan.run(true, true).unwrap().finish().unwrap();
    assert!(files_in(dir.path()).is_empty());
}

/// A person's login can be named scanopy too.
#[test]
fn only_the_installs_own_account_is_deleted() {
    let login = "scanopy:x:1000:1000:,,,:/home/scanopy:/bin/bash\n";
    let service = "scanopy:x:998:998::/opt/scanopy:/usr/sbin/nologin\n";
    assert!(!linux::is_service_account(login));
    assert!(linux::is_service_account(service));
}
