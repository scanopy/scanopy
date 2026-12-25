//! Safe functions over the Windows IP Helper API (`iphlpapi`): ARP requests and ICMP echo.
//! Neither needs Npcap or administrator rights.

use std::net::Ipv4Addr;

use mac_address::MacAddress;
use windows::Win32::Foundation::{HANDLE, WIN32_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, IP_SUCCESS, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, SendARP,
};

/// The address as the API takes it: network byte order in memory.
fn in_addr(ip: Ipv4Addr) -> u32 {
    u32::from_ne_bytes(ip.octets())
}

fn mac_address(bytes: [u8; 8]) -> MacAddress {
    let [a, b, c, d, e, f, ..] = bytes;
    MacAddress::new([a, b, c, d, e, f])
}

/// Asks `ip` for its MAC address. `None` when the answer holds no full address.
pub fn send_arp(ip: Ipv4Addr) -> windows::core::Result<Option<MacAddress>> {
    let mut mac = [0u8; 8];
    let mut len: u32 = 6;
    // SAFETY: `mac` is writable and holds more than the `len` bytes the call may write.
    let result = unsafe { SendARP(in_addr(ip), 0, mac.as_mut_ptr().cast(), &mut len) };
    arp_answer(result, mac, len)
}

/// What `SendARP` returned: its result code, and the address it wrote with its length.
fn arp_answer(result: u32, mac: [u8; 8], len: u32) -> windows::core::Result<Option<MacAddress>> {
    WIN32_ERROR(result).ok()?;
    Ok((len >= 6).then(|| mac_address(mac)))
}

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
        // An unreachable address comes back as a reply too, with a failure status.
        reply.Status == IP_SUCCESS
    }
}

impl Drop for IcmpEcho {
    fn drop(&mut self) {
        // SAFETY: `open` got the handle, and nothing uses it after this.
        let _ = unsafe { IcmpCloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{ERROR_BAD_NET_NAME, ERROR_GEN_FAILURE};

    #[test]
    fn an_arp_answer_needs_success_and_a_full_address() {
        let mac = [1, 2, 3, 4, 5, 6, 0, 0];
        assert_eq!(
            arp_answer(0, mac, 6).unwrap(),
            Some(MacAddress::new([1, 2, 3, 4, 5, 6]))
        );
        assert_eq!(arp_answer(0, mac, 0).unwrap(), None);
        assert!(arp_answer(ERROR_BAD_NET_NAME.0, mac, 6).is_err());
        assert!(arp_answer(ERROR_GEN_FAILURE.0, mac, 6).is_err());
    }

    /// Loopback always answers, so this fails when a buffer size, the byte order or the reply read
    /// is wrong. A sweep would show the same mistake only as silent hosts.
    #[test]
    fn loopback_answers_an_echo() {
        assert!(IcmpEcho::open().unwrap().answers(Ipv4Addr::LOCALHOST, 1000));
    }
}
