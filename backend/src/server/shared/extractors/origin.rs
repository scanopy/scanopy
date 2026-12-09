//! The address a request was made to, which [`ServerConfig::public_url_mismatched`] compares the
//! configured public URL against.
//!
//! [`ServerConfig::public_url_mismatched`]: crate::server::config::ServerConfig::public_url_mismatched

use std::convert::Infallible;

use axum::{
    extract::FromRequestParts,
    http::{HeaderMap, header, request::Parts},
};

/// The origin the browser opened the app at, as `scheme://host[:port]`. `None` when the request
/// names no host.
///
/// Read from the `Origin` header, which a browser sends on cross-origin requests and on every
/// request that isn't a GET or HEAD. A same-origin GET carries none, so the `Host` header stands
/// in, with the scheme from `X-Forwarded-Proto` when a proxy that terminates TLS sets it, and
/// `http` otherwise, since the server itself serves only plain HTTP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestOrigin(pub Option<String>);

impl RequestOrigin {
    pub fn from_headers(headers: &HeaderMap) -> Self {
        let text = |name| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|v| !v.is_empty())
        };
        if let Some(origin) = text(header::ORIGIN) {
            return Self(Some(origin.to_string()));
        }
        let scheme = text(header::HeaderName::from_static("x-forwarded-proto"))
            .and_then(|proto| proto.split(',').next())
            .map(str::trim)
            .unwrap_or("http");
        Self(text(header::HOST).map(|host| format!("{scheme}://{host}")))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for RequestOrigin {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self::from_headers(&parts.headers))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_static(value));
        }
        map
    }

    /// The `Origin` header wins; without it the host is read over the proxy's scheme, or plain
    /// HTTP.
    #[test]
    fn the_origin_header_wins_and_host_stands_in_for_it() {
        let read = |pairs| RequestOrigin::from_headers(&headers(pairs)).0;
        assert_eq!(
            read(&[("origin", "https://a.example"), ("host", "b.example")]),
            Some("https://a.example".to_string())
        );
        assert_eq!(
            read(&[("host", "10.0.0.5:60072")]),
            Some("http://10.0.0.5:60072".to_string())
        );
        assert_eq!(
            read(&[("host", "scanopy.example"), ("x-forwarded-proto", "https")]),
            Some("https://scanopy.example".to_string())
        );
        assert_eq!(read(&[]), None);
    }
}
