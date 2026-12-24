#[cfg(target_os = "linux")]
use crate::daemon::utils::base::{DaemonUtils, soft_fd_limit};

#[cfg(target_os = "linux")]
pub struct LinuxDaemonUtils;

#[cfg(target_os = "linux")]
use anyhow::{Error, Result};
#[cfg(target_os = "linux")]
impl DaemonUtils for LinuxDaemonUtils {
    fn new() -> Self {
        Self {}
    }

    fn get_fd_limit() -> Result<usize, Error> {
        Ok(soft_fd_limit())
    }

    fn get_optimal_arp_concurrency(&self) -> Result<usize, Error> {
        // Linux doesn't have the same BPF limitations as macOS
        // Can run more concurrent ARP scans, but still bound by fd limit
        let fd_limit = Self::get_fd_limit()?;
        let reserved = 203;
        let available = fd_limit.saturating_sub(reserved);

        // Each ARP scan holds a raw socket briefly
        // Allow up to 50 concurrent or 10% of available fds, whichever is smaller
        let concurrency = std::cmp::min(50, available / 10);
        let concurrency = std::cmp::max(1, concurrency);

        tracing::debug!(
            fd_limit = fd_limit,
            available = available,
            concurrency = concurrency,
            "Calculated ARP concurrency"
        );

        Ok(concurrency)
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
