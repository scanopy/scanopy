//! FreeBSD (and, via the shared cfg, a future OpenBSD) platform utilities.
//!
//! Gated `target_os = "freebsd"` for now; the code is structured so an OpenBSD arm can reuse it by
//! widening the cfg to `any(target_os = "freebsd", target_os = "openbsd")`.

#[cfg(target_os = "freebsd")]
use crate::daemon::utils::base::DaemonUtils;

#[cfg(target_os = "freebsd")]
#[derive(Clone)]
pub struct BsdDaemonUtils;

#[cfg(target_os = "freebsd")]
impl DaemonUtils for BsdDaemonUtils {
    fn new() -> Self {
        Self {}
    }

    fn deep_scan_concurrency_at(
        &self,
        fd_limit: usize,
        port_batch_size: usize,
        arp_subnet_count: usize,
    ) -> usize {
        // 203 reserved: the three standard streams plus the shared 200. Conservative when the
        // limit is low.
        crate::daemon::utils::base::deep_scan_concurrency(
            fd_limit,
            port_batch_size,
            arp_subnet_count,
            203,
            true,
        )
    }
}
