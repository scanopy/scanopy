//! Safe functions over the Windows IP Helper API (`iphlpapi`): ARP requests, the ARP table and ICMP
//! echo. None of them needs Npcap or administrator rights.

use std::net::Ipv4Addr;

use mac_address::MacAddress;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{
    GetIpNetTable, ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, MIB_IPNETROW_LH,
    MIB_IPNETTABLE, SendARP,
};

/// An error code from `winerror.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Windows error {0}")]
pub struct Win32Error(u32);

/// The address as the API takes it: network byte order in memory.
fn in_addr(ip: Ipv4Addr) -> u32 {
    u32::from_ne_bytes(ip.octets())
}

fn mac_address(bytes: [u8; 8]) -> MacAddress {
    let [a, b, c, d, e, f, ..] = bytes;
    MacAddress::new([a, b, c, d, e, f])
}

/// Asks `ip` for its MAC address. `None` when the answer holds no full address.
pub fn send_arp(ip: Ipv4Addr) -> Result<Option<MacAddress>, Win32Error> {
    let mut mac = [0u8; 8];
    let mut len: u32 = 6;
    // SAFETY: `mac` is writable and holds more than the `len` bytes the call may write.
    let result = unsafe { SendARP(in_addr(ip), 0, mac.as_mut_ptr().cast(), &mut len) };
    match result {
        0 => Ok((len >= 6).then(|| mac_address(mac))),
        code => Err(Win32Error(code)),
    }
}

/// The IPv4 addresses in this machine's ARP table, each with its MAC address.
pub fn arp_table() -> Result<Vec<(Ipv4Addr, MacAddress)>, Win32Error> {
    let mut size: u32 = 0;
    // SAFETY: without a table the call only writes the size it needs.
    unsafe { GetIpNetTable(None, &mut size, true) };
    if size == 0 {
        return Ok(Vec::new());
    }

    // `u64`, so the table is aligned.
    let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
    let table: *mut MIB_IPNETTABLE = buffer.as_mut_ptr().cast();
    // SAFETY: `table` is aligned and has at least `size` writable bytes.
    let result = unsafe { GetIpNetTable(Some(table), &mut size, true) };
    if result != 0 {
        return Err(Win32Error(result));
    }

    // SAFETY: the call succeeded, so the buffer holds a row count and that many rows after it. The
    // rows are reached from the pointer to the whole buffer, since the struct declares only one.
    let rows = unsafe {
        std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).table).cast::<MIB_IPNETROW_LH>(),
            (*table).dwNumEntries as usize,
        )
    };
    Ok(rows
        .iter()
        .map(|row| {
            let ip = Ipv4Addr::from(row.dwAddr.to_ne_bytes());
            (ip, mac_address(row.bPhysAddr))
        })
        .collect())
}

/// `IP_SUCCESS`. An unreachable address comes back as a reply too, with a failure status.
const IP_SUCCESS: u32 = 0;

/// Payload sent with each echo, kept identical to the raw path's for symmetry.
const PAYLOAD_TOKEN: [u8; 8] = *b"scanopy\0";

const REPLY_SIZE: usize = size_of::<ICMP_ECHO_REPLY>() + PAYLOAD_TOKEN.len() + 8;

/// What the API documents for one reply: the struct, the request data echoed back, and eight bytes
/// for an error message. Aligned for the pointer the struct contains.
#[repr(C, align(8))]
struct ReplyBuffer([u8; REPLY_SIZE]);

/// An open ICMP handle. Echo requests go out through it.
pub struct IcmpEcho(HANDLE);

impl IcmpEcho {
    pub fn open() -> windows::core::Result<Self> {
        // SAFETY: the call takes no arguments. `Drop` closes the handle.
        unsafe { IcmpCreateFile() }.map(Self)
    }

    /// Whether `ip` itself answers one echo request within `timeout_ms`.
    pub fn answers(&self, ip: Ipv4Addr, timeout_ms: u32) -> bool {
        let mut reply = ReplyBuffer([0; REPLY_SIZE]);
        // SAFETY: the handle is open, both buffers live for the whole call, and each is passed with
        // its own size.
        let replies = unsafe {
            IcmpSendEcho(
                self.0,
                in_addr(ip),
                PAYLOAD_TOKEN.as_ptr().cast(),
                PAYLOAD_TOKEN.len() as u16,
                None,
                reply.0.as_mut_ptr().cast(),
                REPLY_SIZE as u32,
                timeout_ms,
            )
        };
        if replies == 0 {
            return false;
        }
        // SAFETY: the buffer is larger than the struct and starts with the reply. Any bytes are a
        // valid `ICMP_ECHO_REPLY`, which holds only integers and pointers.
        let reply = unsafe { reply.0.as_ptr().cast::<ICMP_ECHO_REPLY>().read_unaligned() };
        reply.Status == IP_SUCCESS
    }
}

impl Drop for IcmpEcho {
    fn drop(&mut self) {
        // SAFETY: `open` got the handle, and nothing uses it after this.
        let _ = unsafe { IcmpCloseHandle(self.0) };
    }
}
