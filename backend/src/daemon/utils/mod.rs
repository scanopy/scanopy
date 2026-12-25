pub mod app_probe;
pub mod base;
pub mod bsd;
pub mod host_os;
pub mod linux;
pub mod macos;
#[cfg(any(target_os = "linux", test))]
mod memory;
pub mod scanner;
pub mod windows;
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Calls the Windows network API directly: we found no safe wrapper for SendARP, and ping-async needs a second version of the windows crate"
)]
pub mod windows_ip_helper;
