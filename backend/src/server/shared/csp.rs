//! The Content-Security-Policy of the app and of share pages.
//!
//! Neither lets the browser run an inline script it wasn't told about, so markup that reaches a
//! page can't run one. The inline scripts of `index.html` itself are allowed by hash, computed from
//! the HTML being sent ([`WebUi::page`](super::web_assets::WebUi::page)), so a UI build never needs
//! a policy change.

use std::sync::LazyLock;

use base64ct::{Base64, Encoding};
use regex::Regex;
use sha2::{Digest, Sha256};

use super::outbound::{CspDirective, csp_sources};

static SCRIPT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<script\b[^>]*>(.*?)</script").expect("valid pattern"));

/// A CSP source for each inline script in `html`.
pub fn inline_script_hashes(html: &str) -> Vec<String> {
    // A browser turns CRLF and CR into LF before it hashes a script.
    let html = html.replace("\r\n", "\n").replace('\r', "\n");
    SCRIPT
        .captures_iter(&html)
        .filter_map(|script| script.get(1))
        .map(|body| body.as_str())
        .filter(|body| !body.is_empty())
        .map(|body| {
            let hash = Base64::encode_string(&Sha256::digest(body.as_bytes()));
            format!("'sha256-{hash}'")
        })
        .collect()
}

fn script_src(inline_scripts: &[String], hosts: &str) -> String {
    format!("script-src 'self' {} {hosts}", inline_scripts.join(" "))
}

/// The app's policy. Every outside host the browser may reach comes from the browser's outbound
/// connections, so a host with no docs row is refused.
pub fn app_policy(inline_scripts: &[String], oidc_logo_sources: &str) -> String {
    format!(
        "default-src 'self'; \
        {script_src}; \
        style-src 'self' 'unsafe-inline'; \
        img-src 'self' data: blob: {img} {oidc_logo_sources}; \
        font-src 'self'; \
        connect-src 'self' {connect}; \
        frame-src 'self' {frame}; \
        frame-ancestors 'self'; \
        base-uri 'self'; \
        form-action 'self'",
        script_src = script_src(inline_scripts, &csp_sources(CspDirective::Script)),
        img = csp_sources(CspDirective::Img),
        connect = csp_sources(CspDirective::Connect),
        frame = csp_sources(CspDirective::Frame),
    )
}

/// The policy of a share page and its embed. `connect-src 'self'` keeps an access token or
/// topology data from being sent to another origin. PostHog is left out: share pages do not phone
/// home.
pub fn share_policy(inline_scripts: &[String], frame_ancestors: &str) -> String {
    format!(
        "default-src 'self'; \
         {script_src}; \
         style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob:; \
         font-src 'self'; \
         connect-src 'self'; \
         object-src 'none'; \
         base-uri 'none'; \
         form-action 'none'; \
         {frame_ancestors}",
        script_src = script_src(inline_scripts, ""),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_policy_runs_an_unlisted_inline_script_or_eval() {
        let inline = inline_script_hashes("<script>start()</script>");
        for policy in [
            app_policy(&inline, "https://logos.example.com"),
            app_policy(&[], ""),
            share_policy(&inline, "frame-ancestors *"),
        ] {
            let scripts: Vec<&str> = policy
                .split(';')
                .map(str::trim)
                .filter(|directive| directive.starts_with("script-src"))
                .collect();
            assert_eq!(scripts.len(), 1, "{policy}");
            assert!(!scripts[0].contains("'unsafe-"), "{policy}");
        }
    }

    /// The expected value is `printf 'alert(1)' | openssl dgst -sha256 -binary | base64`.
    #[test]
    fn a_script_is_hashed_as_the_browser_hashes_it() {
        assert_eq!(
            inline_script_hashes("<p>text</p><SCRIPT type=\"module\">alert(1)</SCRIPT>"),
            ["'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='"]
        );
    }

    #[test]
    fn every_inline_script_is_hashed_and_a_linked_one_is_not() {
        let html = "<script>\na()\n</script><script src=\"/b.js\"></script><script>c()</script>";
        let hashes = inline_script_hashes(html);
        assert_eq!(hashes.len(), 2);
        assert_ne!(hashes[0], hashes[1]);
    }

    #[test]
    fn line_endings_do_not_change_a_hash() {
        let unix = "<script>\na()\nb()\n</script>";
        assert_eq!(
            inline_script_hashes(&unix.replace('\n', "\r\n")),
            inline_script_hashes(unix)
        );
    }
}
