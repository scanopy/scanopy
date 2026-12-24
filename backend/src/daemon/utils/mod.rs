pub mod app_probe;
pub mod base;
pub mod bsd;
pub mod host_os;
pub mod linux;
pub mod macos;
pub mod scanner;
pub mod windows;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Calls the Windows network API directly: no maintained crate wraps SendARP, the ARP table and ICMP echo"
)]
pub mod windows_ip_helper;
