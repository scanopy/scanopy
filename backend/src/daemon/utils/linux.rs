#[cfg(target_os = "linux")]
use crate::daemon::utils::base::DaemonUtils;

#[cfg(target_os = "linux")]
pub struct LinuxDaemonUtils;

#[cfg(target_os = "linux")]
impl DaemonUtils for LinuxDaemonUtils {
    fn new() -> Self {
        Self {}
    }

    fn available_memory(&self) -> Option<u64> {
        use crate::daemon::utils::memory::CgroupVersion;
        use procfs::Current;

        let machine = procfs::Meminfo::current()
            .ok()
            .and_then(|memory| memory.mem_available);
        let cgroups = procfs::process::Process::myself()
            .and_then(|process| process.cgroups())
            .map(|cgroups| cgroups.0)
            .unwrap_or_default();
        let limits = cgroups.iter().filter_map(|cgroup| {
            let version = if cgroup.hierarchy == 0 {
                CgroupVersion::V2
            } else if cgroup.controllers.iter().any(|name| name == "memory") {
                CgroupVersion::V1
            } else {
                return None;
            };
            version.left(std::path::Path::new("/"), &cgroup.pathname)
        });
        machine.into_iter().chain(limits).min()
    }

    fn deep_scan_concurrency_at(
        &self,
        fd_limit: usize,
        port_batch_size: usize,
        arp_subnet_count: usize,
    ) -> usize {
        // 203 reserved: the three standard streams plus the shared 200.
        crate::daemon::utils::base::deep_scan_concurrency(
            fd_limit,
            port_batch_size,
            arp_subnet_count,
            203,
            false,
        )
    }
}
