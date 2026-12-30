//! The demo (spec 074), at `/demo`.
//!
//! A client of its own: its files, and its own `index.html` for any path under
//! `/demo` that is not one.

use std::path::Path;

use axum::Router;
use axum::http::{HeaderValue, header};
use axum::middleware::map_response;
use axum::routing::get_service;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::caching::{asked_every_time, kept_forever};
use crate::served_config::BrowserTelemetry;

/// The demo's routes, from the folder it was built into. No folder, or one
/// with nothing built in it, mounts nothing, and `/demo` falls to whatever
/// answers every other unknown path.
///
/// Every answer carries the telemetry `connect-src` (spec 086,
/// contracts/served-config-and-csp.md), built once, here, and the two headers
/// that keep a browser from guessing a type or passing a full address on.
///
/// Whether an instance offers the demo is not decided here; the game server
/// layers its feature flag on top.
pub fn router<S>(folder: Option<&Path>, telemetry: &BrowserTelemetry) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let Some(demo) = folder else {
        return Router::new();
    };
    let index = demo.join("index.html");
    if !index.is_file() {
        return Router::new();
    }
    Router::new()
        .nest_service(
            "/demo/assets",
            // The build writes a `.br` beside each compressible file. Sent as
            // it is, it carries `Content-Encoding`, so a compression layer
            // above leaves it alone.
            get_service(ServeDir::new(demo.join("assets")).precompressed_br())
                .layer(map_response(kept_forever)),
        )
        .nest_service(
            "/demo",
            get_service(
                // A folder is not a file, so it gets the page like any other
                // address. Left on, this would redirect `/demo/maps` to
                // `/maps/`, outside the demo.
                ServeDir::new(demo)
                    .append_index_html_on_directories(false)
                    .fallback(ServeFile::new(index)),
            )
            .layer(map_response(asked_every_time)),
        )
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_str(&telemetry.connect_src())
                .unwrap_or_else(|_| HeaderValue::from_static("connect-src 'self' data: blob:")),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{HeaderMap, Request, StatusCode};
    use std::fs;
    use tower::ServiceExt as _;

    const ENGINE: &str = "/demo/assets/engine_bg-D9SKK7e3.wasm";

    fn build(root: &Path) {
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::create_dir_all(root.join("maps")).unwrap();
        fs::write(root.join("index.html"), "the demo").unwrap();
        fs::write(root.join("maps/NOTICE.txt"), "whose maps").unwrap();
        fs::write(root.join("assets/engine_bg-D9SKK7e3.wasm"), "an engine").unwrap();
        fs::write(root.join("assets/engine_bg-D9SKK7e3.wasm.br"), "small").unwrap();
    }

    async fn get(
        app: &Router,
        path: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, HeaderMap, String) {
        let mut request = Request::get(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap();
        (
            parts.status,
            parts.headers,
            String::from_utf8_lossy(&body).into_owned(),
        )
    }

    #[tokio::test]
    async fn a_built_file_goes_out_as_its_brotli_copy_to_a_browser_that_takes_it() {
        let root = tempfile::tempdir().unwrap();
        build(root.path());
        let app: Router = router(Some(root.path()), &BrowserTelemetry::off());

        let (status, headers, body) = get(&app, ENGINE, &[("accept-encoding", "gzip, br")]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "small"));
        assert_eq!(headers["content-encoding"], "br");
        assert_eq!(headers["content-type"], "application/wasm");

        let (status, headers, body) = get(&app, ENGINE, &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "an engine"));
        assert!(headers.get("content-encoding").is_none());
    }

    #[tokio::test]
    async fn every_answer_carries_the_security_headers() {
        let root = tempfile::tempdir().unwrap();
        build(root.path());
        let app: Router = router(Some(root.path()), &BrowserTelemetry::off());

        for path in [
            "/demo",
            "/demo/",
            "/demo/world/demo/play",
            "/demo/maps/NOTICE.txt",
            ENGINE,
            "/demo/assets/missing.js",
        ] {
            let (_, headers, _) = get(&app, path, &[]).await;
            assert_eq!(headers["x-content-type-options"], "nosniff", "{path}");
            assert_eq!(
                headers["referrer-policy"], "strict-origin-when-cross-origin",
                "{path}"
            );
            assert_eq!(
                headers["content-security-policy"], "connect-src 'self' data: blob:",
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn the_page_answers_unknown_addresses_and_a_missing_file_is_a_miss() {
        let root = tempfile::tempdir().unwrap();
        build(root.path());
        let app: Router = router(Some(root.path()), &BrowserTelemetry::off());

        for path in [
            "/demo",
            "/demo/",
            "/demo/world/demo/play",
            "/demo/maps",
            "/demo/maps/",
        ] {
            let (status, headers, body) = get(&app, path, &[]).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::OK, "the demo"),
                "{path}"
            );
            assert_eq!(headers["cache-control"], "no-cache", "{path}");
        }
        let (status, headers, _) = get(&app, "/demo/assets/missing.js", &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(headers.get("cache-control").is_none());
    }

    /// The browser asks whether its copy is still good, and the 304 keeps it
    /// for a year again (research R3).
    #[tokio::test]
    async fn an_unchanged_built_file_stays_kept() {
        let root = tempfile::tempdir().unwrap();
        build(root.path());
        let app: Router = router(Some(root.path()), &BrowserTelemetry::off());

        let (_, headers, _) = get(&app, ENGINE, &[]).await;
        let version = headers["last-modified"].to_str().unwrap().to_owned();
        let (status, headers, _) = get(&app, ENGINE, &[("if-modified-since", &version)]).await;
        assert_eq!(status, StatusCode::NOT_MODIFIED);
        assert_eq!(
            headers["cache-control"],
            "public, max-age=31536000, immutable"
        );
    }

    #[tokio::test]
    async fn nothing_built_mounts_nothing() {
        let empty = tempfile::tempdir().unwrap();
        for folder in [None, Some(empty.path())] {
            let app: Router = router(folder, &BrowserTelemetry::off());
            assert_eq!(get(&app, "/demo/", &[]).await.0, StatusCode::NOT_FOUND);
        }
    }
}
