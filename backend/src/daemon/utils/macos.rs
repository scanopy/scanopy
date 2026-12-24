#[cfg(target_os = "macos")]
use crate::daemon::utils::base::{DaemonUtils, soft_fd_limit};

#[cfg(target_os = "macos")]
#[derive(Clone)]
pub struct MacOsDaemonUtils;

#[cfg(target_os = "macos")]
use anyhow::{Error, Result};
#[cfg(target_os = "macos")]
impl DaemonUtils for MacOsDaemonUtils {
    fn new() -> Self {
        Self {}
    }

    fn get_fd_limit() -> Result<usize, Error> {
        Ok(soft_fd_limit())
    }

    fn get_optimal_arp_concurrency(&self) -> Result<usize, Error> {
        // macOS has limited BPF devices and FD_SET has a fixed-size array (32 on some versions)
        // Opening too many concurrent datalink channels causes index out of bounds panic
        // Keep this conservative to avoid crashing
        Ok(10)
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
