#[cfg(target_os = "macos")]
use crate::daemon::utils::base::DaemonUtils;

#[cfg(target_os = "macos")]
#[derive(Clone)]
pub struct MacOsDaemonUtils;

#[cfg(target_os = "macos")]
impl DaemonUtils for MacOsDaemonUtils {
    fn new() -> Self {
        Self {}
    }

    fn deep_scan_concurrency_at(
        &self,
        fd_limit: usize,
        port_batch_size: usize,
        arp_subnet_count: usize,
    ) -> usize {
        // 203 reserved: the three standard streams plus the shared 200. Conservative under
        // macOS's default soft limit of 256.
        crate::daemon::utils::base::deep_scan_concurrency(
            fd_limit,
            port_batch_size,
            arp_subnet_count,
            203,
            true,
        )
    }
}
