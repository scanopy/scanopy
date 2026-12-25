//! Windows SendARP implementation using the native iphlpapi API.
//! This module provides ARP scanning without requiring Npcap installation.

#[cfg(target_family = "windows")]
use std::net::Ipv4Addr;

#[cfg(target_family = "windows")]
use anyhow::Result;

#[cfg(target_family = "windows")]
use super::types::ArpScanResult;

#[cfg(target_family = "windows")]
const SENDARP_CONCURRENCY: usize = 50;

/// Scan targets using Windows SendARP API, returning results via a streaming channel.
/// Matches the broadcast ARP interface so callers get results as they arrive.
/// Uses scoped threads in chunks for concurrency without requiring a tokio runtime.
#[cfg(target_family = "windows")]
pub fn scan_subnet_streaming(
    targets: Vec<Ipv4Addr>,
) -> Result<std::sync::mpsc::Receiver<ArpScanResult>> {
    let (tx, rx) = std::sync::mpsc::channel();

    std::thread::spawn(move || {
        for chunk in targets.chunks(SENDARP_CONCURRENCY) {
            std::thread::scope(|s| {
                for &ip in chunk {
                    let tx = tx.clone();
                    s.spawn(move || {
                        if let Some(result) = send_arp_single(ip) {
                            let _ = tx.send(result);
                        }
                    });
                }
            });
        }
    });

    Ok(rx)
}

#[cfg(target_family = "windows")]
fn send_arp_single(target_ip: Ipv4Addr) -> Option<ArpScanResult> {
    match crate::daemon::utils::windows_ip_helper::send_arp(target_ip) {
        Ok(Some(mac)) => {
            tracing::trace!(ip = %target_ip, "SendARP success");
            Some(ArpScanResult { ip: target_ip, mac })
        }
        Ok(None) => {
            tracing::trace!(ip = %target_ip, "SendARP returned no full MAC address");
            None
        }
        Err(error) => {
            tracing::trace!(ip = %target_ip, %error, "SendARP failed or no response");
            None
        }
    }
}

// Stub for non-Windows platforms
#[cfg(not(target_family = "windows"))]
pub fn scan_subnet_streaming(
    _targets: Vec<std::net::Ipv4Addr>,
) -> anyhow::Result<std::sync::mpsc::Receiver<super::types::ArpScanResult>> {
    Err(anyhow::anyhow!("SendARP is only available on Windows"))
}
