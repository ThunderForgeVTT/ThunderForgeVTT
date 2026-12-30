//! How long a browser may keep a file.
//!
//! Every file a bundle builds into `assets/` carries a hash of its bytes in
//! its name (`engine_bg-D9SKK7e3.wasm`), so a file at a given name never
//! changes: a new engine is a new name. Those are kept for good. The page
//! that names them is asked for on every load, so a deploy is seen at once.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

/// A built file, named by its own hash: kept until a build renames it. A miss
/// is not kept, because the next build may put a file at that name. A 304
/// repeats the rule: the browser refreshes its copy's lifetime from it.
pub async fn kept_forever(mut response: Response) -> Response {
    if response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    }
    response
}

/// The page that names the built files, and the files that keep their names
/// across builds (the maps, `robots.txt`): asked for again on every load, so a
/// deploy is seen at once. Unchanged, the answer is a cheap 304.
pub async fn asked_every_time(mut response: Response) -> Response {
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-cache"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    fn answer(status: u16) -> Response {
        Response::builder()
            .status(status)
            .body(Body::empty())
            .unwrap()
    }

    fn cache_control(response: &Response) -> Option<&str> {
        response
            .headers()
            .get(header::CACHE_CONTROL)
            .map(|v| v.to_str().unwrap())
    }

    #[tokio::test]
    async fn a_built_file_is_kept_and_a_miss_is_not() {
        for status in [200, 206, 304] {
            assert_eq!(
                cache_control(&kept_forever(answer(status)).await),
                Some("public, max-age=31536000, immutable"),
                "{status}"
            );
        }
        for status in [404, 405, 416, 500] {
            assert_eq!(
                cache_control(&kept_forever(answer(status)).await),
                None,
                "{status}"
            );
        }
    }

    #[tokio::test]
    async fn a_page_is_asked_for_every_time_unless_it_says_otherwise() {
        assert_eq!(
            cache_control(&asked_every_time(answer(200)).await),
            Some("no-cache")
        );
        let mut already = answer(200);
        already
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        assert_eq!(
            cache_control(&asked_every_time(already).await),
            Some("no-store")
        );
    }
}
