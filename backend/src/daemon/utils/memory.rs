//! How much more memory a Linux daemon can take: what its machine has left, or what its container
//! or systemd unit has left when that is less.

use std::path::Path;

/// The two layouts Linux gives a memory cgroup's files.
#[derive(Debug, Clone, Copy)]
pub(super) enum CgroupVersion {
    V1,
    V2,
}

impl CgroupVersion {
    /// Where the hierarchy is mounted, relative to the filesystem root.
    fn mount(self) -> &'static Path {
        Path::new(match self {
            Self::V1 => "sys/fs/cgroup/memory",
            Self::V2 => "sys/fs/cgroup",
        })
    }

    /// What the cgroup in `dir` may still take. `None` when it has no limit of its own.
    fn left_in(self, dir: &Path) -> Option<u64> {
        let (limit, usage, reclaimable) = match self {
            Self::V1 => (
                "memory.limit_in_bytes",
                "memory.usage_in_bytes",
                "total_inactive_file",
            ),
            Self::V2 => ("memory.max", "memory.current", "inactive_file"),
        };
        let read = |file: &str| std::fs::read_to_string(dir.join(file)).ok();
        let bytes = |file: &str| read(file)?.trim().parse::<u64>().ok();
        // V2 writes "max" for no limit, which isn't a number. V1 writes one no machine has the
        // memory for, so the machine's own figure is lower.
        let limit = bytes(limit)?;
        let usage = bytes(usage)?;
        // File cache counts as used, and the kernel drops it when the memory is needed.
        let cache = read("memory.stat")
            .and_then(|stat| {
                stat.lines()
                    .filter_map(|line| line.split_once(' '))
                    .find(|(name, _)| *name == reclaimable)
                    .and_then(|(_, value)| value.trim().parse::<u64>().ok())
            })
            .unwrap_or_default();
        Some(limit.saturating_sub(usage.saturating_sub(cache)))
    }

    /// What the cgroup at `path`, or the parent with the least left, may still take. `None` when
    /// none of them has a limit. `root` is the filesystem root.
    ///
    /// A container can read its host's path for itself with only its own cgroup mounted. The
    /// mount itself is the last parent, so its limit is found then too.
    pub(super) fn left(self, root: &Path, path: &str) -> Option<u64> {
        let mount = root.join(self.mount());
        mount
            .join(path.trim_start_matches('/'))
            .ancestors()
            .take_while(|dir| dir.starts_with(&mount))
            .filter_map(|dir| self.left_in(dir))
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    /// A filesystem root holding one cgroup's `files`.
    fn cgroup(root: &Path, version: CgroupVersion, path: &str, files: &[(&str, String)]) {
        let dir = root.join(version.mount()).join(path);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, content) in files {
            std::fs::write(dir.join(name), format!("{content}\n")).unwrap();
        }
    }

    fn v2(limit: impl ToString, usage: u64, cache: u64) -> [(&'static str, String); 3] {
        [
            ("memory.max", limit.to_string()),
            ("memory.current", usage.to_string()),
            (
                "memory.stat",
                format!("anon 1\ninactive_file {cache}\nslab 2"),
            ),
        ]
    }

    #[test]
    fn file_cache_counts_as_free() {
        let root = tempfile::tempdir().unwrap();
        cgroup(
            root.path(),
            CgroupVersion::V2,
            "",
            &v2(512 * MB, 300 * MB, 100 * MB),
        );
        assert_eq!(CgroupVersion::V2.left(root.path(), "/"), Some(312 * MB));
    }

    /// A systemd unit's own limit, and a lower one on the slice above it.
    #[test]
    fn the_parent_with_the_least_left_wins() {
        let root = tempfile::tempdir().unwrap();
        let unit = "system.slice/scanopy-daemon.service";
        cgroup(
            root.path(),
            CgroupVersion::V2,
            unit,
            &v2(900 * MB, 100 * MB, 0),
        );
        assert_eq!(CgroupVersion::V2.left(root.path(), unit), Some(800 * MB));
        cgroup(
            root.path(),
            CgroupVersion::V2,
            "system.slice",
            &v2(500 * MB, 200 * MB, 0),
        );
        assert_eq!(CgroupVersion::V2.left(root.path(), unit), Some(300 * MB));
    }

    #[test]
    fn no_limit_and_no_files_are_no_answer() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(CgroupVersion::V2.left(root.path(), "/"), None);
        cgroup(root.path(), CgroupVersion::V2, "", &v2("max", 300 * MB, 0));
        assert_eq!(CgroupVersion::V2.left(root.path(), "/"), None);
    }

    /// Docker on cgroup v1 shows the container its path on the host, which isn't mounted inside.
    #[test]
    fn a_v1_container_reads_the_limit_at_its_mount() {
        let root = tempfile::tempdir().unwrap();
        let files = [
            ("memory.limit_in_bytes", (512 * MB).to_string()),
            ("memory.usage_in_bytes", (112 * MB).to_string()),
            ("memory.stat", format!("total_inactive_file {}", 12 * MB)),
        ];
        cgroup(root.path(), CgroupVersion::V1, "", &files);
        assert_eq!(
            CgroupVersion::V1.left(root.path(), "/docker/abc"),
            Some(412 * MB)
        );
    }
}
