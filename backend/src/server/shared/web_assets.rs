//! The built UI, optionally compiled into the server binary.
//!
//! There are three ways the server can serve the web app. [`resolve`] picks
//! one at startup, in this order:
//!
//! 1. `SCANOPY_WEB_EXTERNAL_PATH` is set and holds an `index.html` — serve
//!    that directory from disk. This is what the Docker image does
//!    (`/app/static`), and it stays the override for anyone who wants to swap
//!    the UI without a rebuild. A path without a readable `index.html` (a
//!    failed or wiped UI build) falls through to (2) or (3) with a warning
//!    rather than stopping the server.
//! 2. The binary was built with `--features embed-ui` — serve the copy
//!    compiled in. This is what makes the standalone release artifact a
//!    single file with nothing beside it.
//! 3. Neither — API-only. Intended for a debug build behind `vite dev`; in a
//!    release build it almost always means a from-source build that left out
//!    `embed-ui`, so it warns.
//!
//! `index.html` is sent only by [`WebUi::page`], which allows the page's own
//! inline scripts in its Content-Security-Policy. Every other response here
//! sets only `Content-Type`: cache-control and the other security headers come
//! from the layers wrapping the whole router, so embedded and on-disk serving
//! stay identical in everything but the source of the bytes.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::{
    Router,
    http::{HeaderValue, StatusCode, Uri, header},
    response::{Html, IntoResponse, Response},
    routing::any,
};
use tower_http::services::ServeDir;

use super::csp;

const INDEX: &str = "index.html";

#[cfg(feature = "embed-ui")]
mod embedded {
    use axum::http::header;
    use axum::response::{IntoResponse, Response};
    use rust_embed::Embed;

    /// The SvelteKit build output. Compiled in only under `embed-ui` — the
    /// folder exists only after a UI build, so an unconditional embed would
    /// break `cargo build` for anyone who hasn't run one.
    #[derive(Embed)]
    #[folder = "../ui/build"]
    struct WebAssets;

    pub fn index_html() -> Option<String> {
        let file = WebAssets::get(super::INDEX)?;
        String::from_utf8(file.data.into_owned()).ok()
    }

    pub fn asset(path: &str) -> Option<Response> {
        let file = WebAssets::get(path)?;
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        Some(
            (
                [(header::CONTENT_TYPE, mime.as_ref().to_string())],
                file.data.into_owned(),
            )
                .into_response(),
        )
    }
}

/// Whether this binary carries a compiled-in UI.
pub fn is_embedded() -> bool {
    cfg!(feature = "embed-ui")
}

/// The compiled-in `index.html`, or `None` when no UI is embedded.
fn embedded_index_html() -> Option<String> {
    #[cfg(feature = "embed-ui")]
    {
        embedded::index_html()
    }
    #[cfg(not(feature = "embed-ui"))]
    {
        None
    }
}

/// A compiled-in file other than the page, or `None` when there is no such file.
fn embedded_asset(uri: &Uri) -> Option<Response> {
    #[cfg(feature = "embed-ui")]
    {
        embedded::asset(uri.path().trim_start_matches('/'))
    }
    #[cfg(not(feature = "embed-ui"))]
    {
        let _ = uri;
        None
    }
}

/// The source the server serves the web app from, as chosen by [`resolve`].
#[derive(Debug)]
pub enum WebUi {
    /// Served from `SCANOPY_WEB_EXTERNAL_PATH`.
    External {
        path: PathBuf,
    },
    Embedded,
    Disabled,
}

impl WebUi {
    pub fn is_enabled(&self) -> bool {
        !matches!(self, WebUi::Disabled)
    }

    /// The current `index.html`. Read from disk each time for an external path, so a UI rebuilt
    /// under a running server is served with the scripts and assets it now names.
    async fn index_html(&self) -> io::Result<String> {
        match self {
            WebUi::External { path } => tokio::fs::read_to_string(path.join(INDEX)).await,
            WebUi::Embedded => embedded_index_html().ok_or_else(|| io::ErrorKind::NotFound.into()),
            WebUi::Disabled => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// Respond with `index.html` under the policy `policy` builds from the CSP sources of the
    /// page's own inline scripts. Answers 503 while the file can't be read, as during a UI rebuild.
    pub async fn page(&self, policy: impl FnOnce(&[String]) -> String) -> Response {
        const UNAVAILABLE: (StatusCode, &str) = (
            StatusCode::SERVICE_UNAVAILABLE,
            "The web UI is unavailable. Try again in a minute.",
        );
        let html = match self.index_html().await {
            Ok(html) => html,
            Err(e) => {
                tracing::error!(error = %e, "The web UI's index.html could not be read");
                return UNAVAILABLE.into_response();
            }
        };
        let policy = match HeaderValue::try_from(policy(&csp::inline_script_hashes(&html))) {
            Ok(policy) => policy,
            Err(e) => {
                tracing::error!(error = %e, "The web UI's Content-Security-Policy is not a valid header");
                return UNAVAILABLE.into_response();
            }
        };
        ([(header::CONTENT_SECURITY_POLICY, policy)], Html(html)).into_response()
    }

    /// Add the web app to `router`: its assets, and the page for every path that is neither an
    /// asset nor a route, because the SPA owns client-side routing.
    pub fn mount(self: &Arc<Self>, router: Router, oidc_logo_sources: String) -> Router {
        let ui = self.clone();
        let page = move || {
            let (ui, oidc_logo_sources) = (ui.clone(), oidc_logo_sources.clone());
            async move {
                ui.page(|scripts| csp::app_policy(scripts, &oidc_logo_sources))
                    .await
            }
        };
        let index = any(page.clone());
        let router = match self.as_ref() {
            WebUi::External { path } => router.fallback_service(
                ServeDir::new(path)
                    .append_index_html_on_directories(false)
                    .fallback(any(page)),
            ),
            WebUi::Embedded => router.fallback(move |uri: Uri| {
                let page = page.clone();
                async move {
                    match embedded_asset(&uri) {
                        Some(asset) => asset,
                        None => page().await,
                    }
                }
            }),
            WebUi::Disabled => return router,
        };
        // Served as an asset, the file would go out without the page's policy.
        router.route(&format!("/{INDEX}"), index)
    }
}

/// A web UI configuration that is almost certainly not what the operator
/// meant. `Display` is the startup log line, and names the fix.
#[derive(Debug, PartialEq, Eq)]
pub enum WebUiWarning {
    /// `SCANOPY_WEB_EXTERNAL_PATH` is set but its `index.html` can't be read.
    ExternalMissingIndex {
        path: PathBuf,
        reason: io::ErrorKind,
        fell_back_to_embedded: bool,
    },
    /// A release build with no compiled-in UI and no external path.
    NoUiInReleaseBuild,
}

impl fmt::Display for WebUiWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WebUiWarning::ExternalMissingIndex {
                path,
                reason,
                fell_back_to_embedded: true,
            } => write!(
                f,
                "SCANOPY_WEB_EXTERNAL_PATH is set, but {}/index.html could not be read ({reason}). \
                 Serving the UI compiled into the binary instead. Fix the path, or unset it.",
                path.display()
            ),
            WebUiWarning::ExternalMissingIndex {
                path,
                reason,
                fell_back_to_embedded: false,
            } => write!(
                f,
                "SCANOPY_WEB_EXTERNAL_PATH is set, but {}/index.html could not be read ({reason}), \
                 and this binary has no UI compiled in, so the web UI is disabled (API-only). \
                 Fix the path, or run the scanopy-server release binary, which serves the UI itself.",
                path.display()
            ),
            WebUiWarning::NoUiInReleaseBuild => f.write_str(
                "The web UI is disabled (API-only): this binary was built without the embed-ui \
                 feature and SCANOPY_WEB_EXTERNAL_PATH is unset. Run the scanopy-server release \
                 binary, rebuild with `--features embed-ui`, or point SCANOPY_WEB_EXTERNAL_PATH at \
                 a UI build. Ignore this if another server hosts the UI.",
            ),
        }
    }
}

/// Pick where the web app comes from. See the module docs for the order.
///
/// `embedded` and `dev_build` are parameters rather than read from `cfg!` so
/// every branch is testable from one build.
pub fn resolve(
    external_path: Option<&Path>,
    embedded: bool,
    dev_build: bool,
) -> (WebUi, Option<WebUiWarning>) {
    let fallback = if embedded {
        WebUi::Embedded
    } else {
        WebUi::Disabled
    };

    match external_path {
        Some(path) => match std::fs::read_to_string(path.join(INDEX)) {
            Ok(_) => (
                WebUi::External {
                    path: path.to_path_buf(),
                },
                None,
            ),
            Err(e) => (
                fallback,
                Some(WebUiWarning::ExternalMissingIndex {
                    path: path.to_path_buf(),
                    reason: e.kind(),
                    fell_back_to_embedded: embedded,
                }),
            ),
        },
        None if embedded || dev_build => (fallback, None),
        None => (fallback, Some(WebUiWarning::NoUiInReleaseBuild)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::shared::outbound::local_client;

    #[test]
    fn external_path_with_index_serves_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<html>disk</html>").unwrap();

        let (ui, warning) = resolve(Some(dir.path()), true, false);

        assert!(warning.is_none());
        assert!(matches!(ui, WebUi::External { .. }));
    }

    #[test]
    fn external_path_without_index_falls_back_to_embedded() {
        let dir = tempfile::tempdir().unwrap();

        let (ui, warning) = resolve(Some(dir.path()), true, false);

        assert!(matches!(ui, WebUi::Embedded));
        assert!(matches!(
            warning,
            Some(WebUiWarning::ExternalMissingIndex {
                reason: io::ErrorKind::NotFound,
                fell_back_to_embedded: true,
                ..
            })
        ));
    }

    #[test]
    fn external_path_without_index_or_embed_runs_api_only_instead_of_failing() {
        let missing = tempfile::tempdir().unwrap().path().join("build");

        let (ui, warning) = resolve(Some(&missing), false, false);

        assert!(!ui.is_enabled());
        assert!(matches!(
            warning,
            Some(WebUiWarning::ExternalMissingIndex {
                fell_back_to_embedded: false,
                ..
            })
        ));
    }

    #[test]
    fn api_only_warns_only_in_release_builds() {
        let (release_ui, release_warning) = resolve(None, false, false);
        let (dev_ui, dev_warning) = resolve(None, false, true);

        assert!(!release_ui.is_enabled());
        assert_eq!(release_warning, Some(WebUiWarning::NoUiInReleaseBuild));
        assert!(!dev_ui.is_enabled());
        assert!(dev_warning.is_none());
    }

    #[test]
    fn embedded_ui_without_external_path_is_silent() {
        let (ui, warning) = resolve(None, true, false);

        assert!(matches!(ui, WebUi::Embedded));
        assert!(warning.is_none());
    }

    /// A running server for the web app in `dir`, and its address.
    async fn serve(dir: &Path) -> String {
        let (ui, _) = resolve(Some(dir), false, false);
        let app = Arc::new(ui).mount(Router::new(), String::new());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        address
    }

    async fn get(url: String) -> (StatusCode, Option<String>, String) {
        let response = local_client()
            .build()
            .unwrap()
            .get(url)
            .send()
            .await
            .unwrap();
        let policy = response
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .map(|value| value.to_str().unwrap().to_string());
        (response.status(), policy, response.text().await.unwrap())
    }

    #[tokio::test]
    async fn the_page_allows_its_own_scripts_on_every_path_and_after_a_rebuild() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join(INDEX);
        std::fs::write(&index, "<script>first()</script>").unwrap();
        std::fs::write(dir.path().join("app.js"), "asset()").unwrap();
        let server = serve(dir.path()).await;

        for html in ["<script>first()</script>", "<script>rebuilt()</script>"] {
            std::fs::write(&index, html).unwrap();
            let own_script = csp::inline_script_hashes(html).remove(0);
            for path in ["/", "/index.html", "/login?next=1"] {
                let (status, policy, body) = get(format!("{server}{path}")).await;
                assert_eq!((status, body.as_str()), (StatusCode::OK, html), "{path}");
                assert!(policy.unwrap().contains(&own_script), "{path}");
            }
        }

        let (_, policy, body) = get(format!("{server}/app.js")).await;
        assert_eq!((policy, body.as_str()), (None, "asset()"));
    }

    #[tokio::test]
    async fn a_page_that_cannot_be_read_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join(INDEX);
        std::fs::write(&index, "<html></html>").unwrap();
        let server = serve(dir.path()).await;
        std::fs::remove_file(&index).unwrap();

        assert_eq!(get(server).await.0, StatusCode::SERVICE_UNAVAILABLE);
    }
}
