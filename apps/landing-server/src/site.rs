//! The built site: the homepage, its files, the demo and the served telemetry
//! config (research R5).

use std::path::Path;

use axum::Router;
use axum::extract::Request;
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, Version, header};
use axum::middleware::{Next, from_fn, from_fn_with_state, map_response};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get_service;
use thunderforge_site::caching::{asked_every_time, kept_forever};
use thunderforge_site::demo;
use thunderforge_site::served_config::{self, BrowserTelemetry};
use tower_http::CompressionLevel;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{Predicate as _, SizeAbove};
use tower_http::services::{ServeDir, ServeFile};

use crate::memory::{Memory, from_memory};

/// The page at `/`, in the site's folder.
pub const HOMEPAGE: &str = "index.html";

/// The gzip level nginx used; `compress.mjs` measures the demo's `bytes.gz` at
/// it.
const GZIP_LEVEL: i32 = 6;

/// Below this a gzip header costs more than it saves.
const GZIP_FROM_BYTES: u64 = 32;

/// The longest path and the longest name in one that a file can have. Past
/// them the file system reports an error, not a miss.
const LONGEST_PATH: usize = 1024;
const LONGEST_NAME: usize = 255;

pub fn router(folder: &Path, telemetry: &BrowserTelemetry) -> Router {
    let files = Router::new()
        .route_service(
            "/",
            get_service(ServeFile::new(folder.join(HOMEPAGE)).precompressed_br())
                .layer(map_response(asked_every_time)),
        )
        .nest_service(
            "/assets",
            get_service(
                ServeDir::new(folder.join("assets"))
                    .append_index_html_on_directories(false)
                    .precompressed_br(),
            )
            .layer(map_response(kept_forever)),
        )
        .merge(demo::router(Some(&folder.join("demo")), telemetry))
        .merge(served_config::router(telemetry, || true))
        .fallback_service(
            get_service(
                ServeDir::new(folder)
                    .append_index_html_on_directories(false)
                    .precompressed_br(),
            )
            .layer(map_response(asked_every_time)),
        )
        .layer(from_fn(honest_ranges))
        .layer(from_fn(no_impossible_names));
    compressed(files).layer(from_fn_with_state(Memory::of(folder), from_memory))
}

/// `routes`, gzipped for a browser that accepts it.
pub fn compressed(routes: Router) -> Router {
    routes
        .layer(
            CompressionLayer::new()
                .quality(CompressionLevel::Precise(GZIP_LEVEL))
                .compress_when(SizeAbove::new(GZIP_FROM_BYTES).and(worth_compressing)),
        )
        .layer(map_response(weak_tag_when_compressed))
        .layer(from_fn(always_acceptable))
}

fn worth_compressing(_: StatusCode, _: Version, headers: &HeaderMap, _: &Extensions) -> bool {
    let Some(kind) = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
    else {
        return false;
    };
    matches!(
        kind.trim(),
        "text/html"
            | "text/css"
            | "text/javascript"
            | "application/javascript"
            | "application/json"
            | "image/svg+xml"
            | "application/wasm"
    )
}

/// `CompressionLayer` leaves the `ETag` alone, so a gzipped answer and a plain
/// one would share a strong tag, which promises the same bytes. The `.br`
/// copies are files with tags of their own.
async fn weak_tag_when_compressed(mut response: Response) -> Response {
    let headers = response.headers_mut();
    if headers
        .get(header::CONTENT_ENCODING)
        .is_some_and(|v| v == "gzip")
        && let Some(tag) = headers.get(header::ETAG).and_then(|v| v.to_str().ok())
        && !tag.starts_with("W/")
        && let Ok(weak) = HeaderValue::from_str(&format!("W/{tag}"))
    {
        headers.insert(header::ETAG, weak);
    }
    response
}

/// `CompressionLayer` refuses with 406 when a browser rules out every encoding,
/// the plain file included (`identity;q=0`). nginx sends the plain file, and a
/// page is worth more than a refusal.
async fn always_acceptable(request: Request, next: Next) -> Response {
    let mut plain = without_body(&request);
    plain.headers_mut().remove(header::ACCEPT_ENCODING);
    let answer = next.clone().run(request).await;
    if answer.status() == StatusCode::NOT_ACCEPTABLE {
        return next.run(plain).await;
    }
    answer
}

/// The same request, to ask again. Only GET and HEAD get this far.
fn without_body(request: &Request) -> Request {
    let mut copy = Request::new(axum::body::Body::empty());
    *copy.method_mut() = request.method().clone();
    *copy.uri_mut() = request.uri().clone();
    *copy.headers_mut() = request.headers().clone();
    copy
}

/// A name no file can have is a miss, not a failure.
async fn no_impossible_names(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if path.len() > LONGEST_PATH || path.split('/').any(|name| name.len() > LONGEST_NAME) {
        return StatusCode::NOT_FOUND.into_response();
    }
    next.run(request).await
}

/// `ServeDir` does not read `If-Range`, and refuses more than one range. A
/// browser resuming a download of a file that has changed since would join two
/// different files, so a part is sent only when its copy is still the current
/// one. Otherwise, as for several ranges at once, it gets the whole file.
async fn honest_ranges(mut request: Request, next: Next) -> Response {
    let headers = request.headers_mut();
    let several = headers
        .get(header::RANGE)
        .is_some_and(|v| v.as_bytes().contains(&b','));
    if several {
        headers.remove(header::RANGE);
    }
    let copy = headers.remove(header::IF_RANGE);
    let (Some(copy), true) = (copy, headers.contains_key(header::RANGE)) else {
        return next.run(request).await;
    };

    let mut whole = without_body(&request);
    whole.headers_mut().remove(header::RANGE);

    let part = next.clone().run(request).await;
    let current = [header::ETAG, header::LAST_MODIFIED]
        .iter()
        .any(|name| part.headers().get(name) == Some(&copy));
    if current { part } else { next.run(whole).await }
}
