//! Unauthenticated static-file mounts.
//!
//! The asset directory, and the built web client. Nothing here looks at who
//! is asking, which is why it no longer shares the word `serve` with
//! [`crate::assets_serve`] — that module is entirely permission checks that
//! happen to end in bytes, and the two being named alike invited exactly the
//! wrong assumption about this one.
//!
//! # One process serves the whole app
//!
//! The client is a directory beside the binary, named at runtime by
//! `--static-dir` / `STATIC_DIR`, never bytes inside it. Two things used to
//! stop the server from serving it, and a second nginx image stood in front
//! to cover for both:
//!
//! 1. The bundle asks for `/assets/entry/*.js`, `/assets/chunks/*.js` and
//!    `/assets/static/*.css`, and `/assets` was the upload directory alone, so
//!    every script and stylesheet was a 404. `/assets` now tries the bundle
//!    first and the uploads second.
//! 2. The client routes in the browser, so `/world/abc/play` is no file. Any
//!    path that is neither a file nor under `/api` now answers with the
//!    client's `index.html`.
//!
//! A server with no client built — every development and test run, where vite
//! serves the frontend — has no `index.html` to hand out, and answers an
//! unknown path with the JSON 404 it always has.
//!
//! # Kept until its name changes
//!
//! Every file the bundle builds into `assets/` carries a hash of its bytes in
//! its name (`engine_bg-D9SKK7e3.wasm`), so a file at a given name never
//! changes: a new engine is a new name. Those are sent as kept forever, and a
//! visitor downloads the engine once, not once per visit. The page that names
//! them is sent as `no-cache`, so a deploy is seen on the next load. Uploads
//! share `/assets` but keep their names across edits, so they are left alone.
//! The rule itself, and the demo's routes, are in `thunderforge_site`, shared
//! with the homepage server (spec 130).

use crate::config::Directories;
use crate::errors::handler_404;
use crate::settings::features::{DEMO, flag_on};
use crate::state::AppState;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Router, middleware::map_response, routing::get_service};
use std::path::Path;
use thunderforge_site::caching::{asked_every_time, kept_forever};
use tower_http::services::{ServeDir, ServeFile};

/// Spec 105: a world link's card, and noindex on every world page.
pub mod world_preview;

pub fn router<S>(directories: &Directories) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let client = Path::new(&directories.static_files);
    let index = client.join("index.html");

    let mut router = Router::new().nest_service(
        "/assets",
        get_service(
            ServeDir::new(client.join("assets"))
                .fallback(ServeDir::new(&directories.asset_directory)),
        ),
    );
    // The folders the bundle builds into; no upload is ever written there.
    // The build writes a `.br` and a `.gz` beside each compressible file
    // (spec 080 R4). Sent as they are, they carry `Content-Encoding`, so the
    // compression layer leaves them alone and they keep `Accept-Ranges`; a
    // client that takes neither gets the original, in parts if it asks.
    for folder in ["entry", "chunks", "static"] {
        router = router.nest_service(
            &format!("/assets/{folder}"),
            get_service(
                ServeDir::new(client.join("assets").join(folder))
                    .precompressed_br()
                    .precompressed_gzip(),
            )
            .layer(map_response(kept_forever)),
        );
    }

    if index.is_file() {
        // An invitation link admits whoever holds it, and a world link
        // (spec 088, FR-011) joins a world. The page's own robots meta is
        // written by script, which not every crawler runs, so the response
        // says it too.
        for prefix in ["/invite", "/join"] {
            router = router.nest_service(
                prefix,
                get_service(ServeFile::new(&index))
                    .layer(map_response(asked_every_time))
                    .layer(map_response(not_indexed)),
            );
        }
        router.fallback_service(
            get_service(
                ServeDir::new(client)
                    .append_index_html_on_directories(true)
                    .fallback(ServeFile::new(index)),
            )
            .layer(map_response(asked_every_time)),
        )
    } else {
        router.fallback(handler_404)
    }
}

/// A page no search engine should list or follow links from, and whose
/// address (it holds a code) no outbound request should carry as a referrer.
async fn not_indexed(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::HeaderName::from_static("x-robots-tag"),
        HeaderValue::from_static("noindex, nofollow"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

/// Answers "not found" for the demo while the instance does not offer it
/// (spec 074 FR-015).
///
/// Asked per request, because the flag is a setting and an administrator
/// switching it must not need a restart. Off is the default and the answer
/// when the setting cannot be read.
pub async fn require_demo_offered(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if flag_on(&state, DEMO).await.unwrap_or(false) {
        next.run(request).await
    } else {
        handler_404().await.into_response()
    }
}

#[cfg(test)]
mod tests;
