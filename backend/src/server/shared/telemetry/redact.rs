//! Strips network and credential data from free text bound for a telemetry service.
//!
//! `linkify` finds URLs, bare domain names and email addresses. IP addresses, CIDRs and MAC
//! addresses are found by cutting the rest into tokens and parsing each with the real type.
//! Credential values are found by the key in front of them (`password=…`, `Bearer …`).

use std::{borrow::Cow, net::IpAddr, str::FromStr, sync::LazyLock};

use linkify::{LinkFinder, LinkKind};
use regex::{Captures, Regex};

pub const URL: &str = "<url>";
pub const IP: &str = "<ip>";
pub const MAC: &str = "<mac>";
pub const HOSTNAME: &str = "<hostname>";
pub const SECRET: &str = "<redacted>";

/// `password=…`, `token: …`, `community: "…"` and the like: the key stays, the value goes.
static SECRET_ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b((?:[a-z_-]*_)?(?:password|passwd|pwd|passphrase|secret|token|api[_-]?key|apikey|access[_-]?key|private[_-]?key|community|credentials?|authorization))(\s*[=:]\s*)("[^"]*"|'[^']*'|[^\s,;)]+)"#,
    )
    .expect("fixed pattern")
});

/// `Bearer <token>` / `Basic <credentials>`.
static AUTH_SCHEME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}").expect("fixed pattern")
});

/// A run of the characters IP and MAC addresses are written with.
static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9.:%/\[\]@_-]+").expect("fixed pattern"));

/// `text` with every URL, domain name, IP address or CIDR, MAC address and credential value
/// replaced by a placeholder. Email addresses are left whole.
pub fn redact(text: &str) -> Cow<'_, str> {
    let links = redact_links(text);
    // Schemes first, so `Authorization: Bearer x` loses the token and not just the word `Bearer`.
    let schemes =
        AUTH_SCHEME.replace_all(&links, |caps: &Captures| format!("{} {SECRET}", &caps[1]));
    let secrets = SECRET_ASSIGNMENT.replace_all(&schemes, |caps: &Captures| {
        // A value already reduced to a placeholder stays as it is.
        if caps[3].starts_with('<') {
            caps[0].to_string()
        } else {
            format!("{}{}{SECRET}", &caps[1], &caps[2])
        }
    });
    let tokens = TOKEN.replace_all(&secrets, |caps: &Captures| redact_token(&caps[0]));
    if tokens == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(tokens.into_owned())
    }
}

/// URLs and bare domain names replaced; email addresses kept.
fn redact_links(text: &str) -> String {
    let mut finder = LinkFinder::new();
    finder.url_must_have_scheme(false);
    let mut out = String::with_capacity(text.len());
    for span in finder.spans(text) {
        match span.kind() {
            Some(LinkKind::Url) => out.push_str(link_placeholder(span.as_str())),
            _ => out.push_str(span.as_str()),
        }
    }
    out
}

/// A link with a scheme is a URL; without one, it is named by its host.
fn link_placeholder(link: &str) -> &'static str {
    if link.contains("://") {
        return URL;
    }
    let host = link.split(['/', '?', '#']).next().unwrap_or(link);
    if is_ip(host) { IP } else { HOSTNAME }
}

/// One token, replaced when it parses as an IP or MAC address. Trailing sentence punctuation and
/// brackets stay outside the decision.
fn redact_token(token: &str) -> String {
    let core = token.trim_end_matches(['.', ':', ',', ']', '/']);
    let trailing = &token[core.len()..];
    let core_start = core.trim_start_matches(['[', '/']);
    let leading = &core[..core.len() - core_start.len()];
    if let Some(placeholder) = classify(core_start) {
        return format!("{leading}{placeholder}{trailing}");
    }
    if core_start.contains('@') && is_email(core_start) {
        return token.to_string();
    }
    // `ip:10.0.0.1`, `via/10.0.0.0/8`: try the parts between separators.
    let mut changed = false;
    let mut rebuilt = String::with_capacity(core_start.len());
    for (index, part) in core_start.split([':', '/', '@']).enumerate() {
        if index > 0 {
            // The separator that preceded this part.
            let offset = rebuilt_source_offset(core_start, index);
            rebuilt.push(core_start.as_bytes()[offset] as char);
        }
        match classify(part) {
            Some(placeholder) => {
                changed = true;
                rebuilt.push_str(placeholder);
            }
            None => rebuilt.push_str(part),
        }
    }
    if changed {
        format!("{leading}{rebuilt}{trailing}")
    } else {
        token.to_string()
    }
}

/// The byte offset of the `index`th separator (1-based) in `text`.
fn rebuilt_source_offset(text: &str, index: usize) -> usize {
    text.match_indices([':', '/', '@'])
        .nth(index - 1)
        .map_or(0, |(offset, _)| offset)
}

/// The placeholder for an IP or MAC address, or `None`.
fn classify(token: &str) -> Option<&'static str> {
    if token.is_empty() || token.contains('@') {
        return None;
    }
    if is_ip(token) {
        return Some(IP);
    }
    if is_mac(token) {
        return Some(MAC);
    }
    None
}

pub(crate) fn is_email(token: &str) -> bool {
    email_address::EmailAddress::from_str(token).is_ok()
}

/// An address, a CIDR (`10.0.0.0/8`), a zoned IPv6 (`fe80::1%eth0`), or an address with a port
/// (`10.0.0.1:161`, `[fe80::1]:22`).
pub(crate) fn is_ip(token: &str) -> bool {
    let token = token.trim_start_matches('[').trim_end_matches(']');
    let address = token
        .split_once('%')
        .map_or(token, |(address, _zone)| address);
    if IpAddr::from_str(address).is_ok() || cidr::IpInet::from_str(address).is_ok() {
        return true;
    }
    if let Some((host, port)) = address.rsplit_once(':')
        && port.parse::<u16>().is_ok()
    {
        let host = host.trim_end_matches(']');
        return IpAddr::from_str(host).is_ok();
    }
    false
}

/// `aa:bb:cc:dd:ee:ff`, `aa-bb-cc-dd-ee-ff` or Cisco's `aabb.ccdd.eeff`.
fn is_mac(token: &str) -> bool {
    if token.len() == 17 && token.chars().filter(|c| matches!(c, ':' | '-')).count() == 5 {
        return mac_address::MacAddress::from_str(token).is_ok();
    }
    let groups: Vec<&str> = token.split('.').collect();
    groups.len() == 3
        && groups
            .iter()
            .all(|g| g.len() == 4 && u16::from_str_radix(g, 16).is_ok())
}

/// Redact every string in `value`, object keys included.
pub fn redact_json(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::String(s) => {
            if let Cow::Owned(redacted) = redact(s) {
                *s = redacted;
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(redact_json),
        serde_json::Value::Object(map) => {
            let entries = std::mem::take(map);
            for (key, mut item) in entries {
                redact_json(&mut item);
                map.insert(redact(&key).into_owned(), item);
            }
        }
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_redacted(input: &str, secret: &str, placeholder: &str) {
        let out = redact(input);
        assert!(!out.contains(secret), "{secret} survived in {out:?}");
        assert!(
            out.contains(placeholder),
            "{placeholder} missing from {out:?}"
        );
    }

    #[test]
    fn ipv4_addresses_cidrs_and_ports() {
        assert_redacted("connect to 192.168.1.20 failed", "192.168.1.20", IP);
        assert_redacted("subnet 10.0.0.0/8 widened", "10.0.0.0", IP);
        assert_redacted("snmp 10.1.2.3:161 timed out", "10.1.2.3", IP);
        assert_redacted("addr=172.16.0.1,", "172.16.0.1", IP);
    }

    #[test]
    fn ipv6_addresses_with_zone_prefix_and_port() {
        assert_redacted("ping fe80::1%eth0 failed", "fe80::1", IP);
        assert_redacted("route 2001:db8::/32", "2001:db8::", IP);
        assert_redacted("dial [2001:db8::5]:22: refused", "2001:db8::5", IP);
    }

    #[test]
    fn mac_addresses_in_every_notation() {
        assert_redacted("chassis 00:1a:2b:3c:4d:5e", "00:1a:2b:3c:4d:5e", MAC);
        assert_redacted("chassis 00-1A-2B-3C-4D-5E", "00-1A-2B-3C-4D-5E", MAC);
        assert_redacted("chassis 001a.2b3c.4d5e", "001a.2b3c.4d5e", MAC);
    }

    #[test]
    fn urls_with_userinfo_or_query_tokens() {
        assert_redacted(
            "GET https://admin:hunter2@nas.local/api failed",
            "hunter2",
            URL,
        );
        assert_redacted(
            "error sending request for url (https://api.example.com/x?token=abc123)",
            "abc123",
            URL,
        );
    }

    #[test]
    fn hostnames() {
        assert_redacted("lookup core-sw1.corp.example failed", "core-sw1", HOSTNAME);
        assert_redacted("host nas.local: unreachable", "nas.local", HOSTNAME);
    }

    #[test]
    fn credential_values() {
        assert_redacted("password=hunter2", "hunter2", SECRET);
        assert_redacted("community: 'public-rw'", "public-rw", SECRET);
        assert_redacted("api_key=abcdef123456", "abcdef123456", SECRET);
        assert_redacted(
            "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.x.y",
            "eyJhbGciOiJIUzI1NiJ9",
            SECRET,
        );
    }

    /// Values that carry no network or credential data come through as they went in.
    #[test]
    fn leaves_identifiers_versions_and_emails() {
        for text in [
            "0380451f-a50b-41cd-ae76-6ce47214d8ff",
            "0.20.5",
            "2026-12-11T10:00:00+00:00",
            "trial_ending",
            "lock timeout after 30s",
            "someone@example.com",
        ] {
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn json_strings_and_keys_are_redacted() {
        let mut value = serde_json::json!({
            "10.0.0.1": ["nas.local", { "detail": "mac 00:1a:2b:3c:4d:5e" }],
            "count": 3,
        });
        redact_json(&mut value);
        let text = value.to_string();
        for secret in ["10.0.0.1", "nas.local", "00:1a:2b:3c:4d:5e"] {
            assert!(!text.contains(secret), "{secret} survived in {text}");
        }
        assert_eq!(value["count"], 3);
    }
}
