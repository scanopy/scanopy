#[cfg(target_family = "windows")]
use crate::daemon::utils::base::DaemonUtils;
#[cfg(target_family = "windows")]
use crate::server::ip_addresses::r#impl::base::WINDOWS_DEVICE_PREFIX;

#[cfg(target_family = "windows")]
use std::collections::HashMap;

#[cfg(target_family = "windows")]
pub struct WindowsDaemonUtils;

#[cfg(target_family = "windows")]
impl DaemonUtils for WindowsDaemonUtils {
    fn new() -> Self {
        Self {}
    }

    /// pnet names an adapter `\Device\NPF_{GUID}`, and Windows shows its friendly name. An adapter
    /// is missing here until Windows has finished checking one of its addresses for duplicates.
    fn interface_aliases() -> HashMap<String, String> {
        match if_addrs::get_if_addrs() {
            Ok(addresses) => addresses
                .into_iter()
                .map(|address| {
                    (
                        format!("{WINDOWS_DEVICE_PREFIX}{}", address.adapter_name),
                        address.name,
                    )
                })
                .collect(),
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "Failed to read the adapters' Windows names, so Interfaces matches only their \\Device\\NPF_ names"
                );
                HashMap::new()
            }
        }
    }

    fn deep_scan_concurrency_at(
        &self,
        fd_limit: usize,
        port_batch_size: usize,
        arp_subnet_count: usize,
    ) -> usize {
        // 200 reserved handles: Windows has no standard-stream descriptors to count.
        crate::daemon::utils::base::deep_scan_concurrency(
            fd_limit,
            port_batch_size,
            arp_subnet_count,
            200,
            false,
        )
    }
}
