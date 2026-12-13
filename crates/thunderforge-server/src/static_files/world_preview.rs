//! Spec 105 (FR-035, FR-036): what a shared world link unfurls as.
//!
//! Every page under `/world/` is the client's `index.html`. With link
//! previews off, the default, it is that file byte for byte: the generic
//! ThunderForge card, saying nothing about the world, not even whether it
//! exists. With previews on, the card's title, description and image become
//! the world's name, the first 200 characters of its description, and its
//! header (else its icon), which `assets_serve::world` then serves to anyone.
//!
//! Either way the answer carries `X-Robots-Tag: noindex, nofollow`: a world
//! is shared by its link, never found by a search engine.

use std::path::PathBuf;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use diesel::prelude::*;
use uuid::Uuid;

use crate::state::AppState;

/// The card's description is cut to this many characters.
pub const DESCRIPTION_CHARS: usize = 200;

/// The world's card, as the page's tags will carry it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldCard {
    pub title: String,
    pub description: String,
    /// A path under `/api/world-assets`, with the image's size.
    pub image: Option<(String, i32, i32)>,
}

/// The routes, only when the client is built: in development vite serves
/// `/world/*`, and this router is empty.
pub fn router(directories: &crate::config::Directories) -> Router<AppState> {
    let index = std::path::Path::new(&directories.static_files).join("index.html");
    if !index.is_file() {
        return Router::new();
    }
    router_for_index(index)
}

/// The routes, serving `index`.
fn router_for_index(index: PathBuf) -> Router<AppState> {
    Router::new()
        .route("/world/{*rest}", get(serve_world_page))
        .layer(axum::Extension(IndexPath(index)))
}

#[derive(Clone)]
struct IndexPath(PathBuf);

async fn serve_world_page(
    State(state): State<AppState>,
    axum::Extension(IndexPath(index)): axum::Extension<IndexPath>,
    headers: HeaderMap,
    Path(rest): Path<String>,
) -> Response {
    let Ok(html) = tokio::fs::read_to_string(&index).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let world_id = rest
        .split('/')
        .next()
        .and_then(|first| Uuid::parse_str(first).ok());

    let card = match world_id {
        Some(world_id) => load_card(&state, world_id).await,
        None => None,
    };
    let body = match card {
        Some(card) => with_card(&html, &card, &origin(&headers)),
        None => html,
    };

    let mut response = ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::HeaderName::from_static("x-robots-tag"),
        HeaderValue::from_static("noindex, nofollow"),
    );
    response
}

/// The card for `world_id`, or `None` when previews are off or there is no
/// such world: the two must look the same from outside.
async fn load_card(state: &AppState, world_id: Uuid) -> Option<WorldCard> {
    let mut conn = state.db_pool.get().ok()?;
    tokio::task::spawn_blocking(move || card_for(&mut conn, world_id).ok().flatten())
        .await
        .ok()
        .flatten()
}

pub fn card_for(conn: &mut PgConnection, world_id: Uuid) -> QueryResult<Option<WorldCard>> {
    use crate::schema::{world_images, worlds};

    let Some((name, description, previews)) = worlds::table
        .find(world_id)
        .select((worlds::name, worlds::description, worlds::link_previews))
        .first::<(String, Option<String>, bool)>(conn)
        .optional()?
    else {
        return Ok(None);
    };
    if !previews {
        return Ok(None);
    }

    let images = world_images::table
        .filter(world_images::world_id.eq(world_id))
        .filter(world_images::role.eq_any(["header", "icon"]))
        .select((
            world_images::role,
            world_images::id,
            world_images::width,
            world_images::height,
        ))
        .load::<(String, Uuid, i32, i32)>(conn)?;
    let pick = |role: &str| images.iter().find(|(r, ..)| r == role);
    let image = pick("header")
        .or_else(|| pick("icon"))
        .map(|(_, id, w, h)| (format!("/api/world-assets/{id}"), *w, *h));

    Ok(Some(WorldCard {
        title: name,
        description: description
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(DESCRIPTION_CHARS)
            .collect(),
        image,
    }))
}

/// `https://host`, from the configured public URL, else from the request.
fn origin(headers: &HeaderMap) -> String {
    if let Some(url) = crate::settings::registry::read_env("THUNDERFORGE_PUBLIC_URL") {
        let trimmed = url.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost");
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("https");
    format!("{proto}://{host}")
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Sets the `content` of every `<meta {attr}="{name}" content="…">` tag.
fn set_meta(html: &str, attr: &str, name: &str, value: &str) -> String {
    let opening = format!("<meta {attr}=\"{name}\" content=\"");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(&opening) {
        let start = at + opening.len();
        out.push_str(&rest[..start]);
        out.push_str(value);
        rest = &rest[start..];
        rest = &rest[rest.find('"').unwrap_or(0)..];
    }
    out.push_str(rest);
    out
}

/// The page with the world's card in place of the generic one.
pub fn with_card(html: &str, card: &WorldCard, origin: &str) -> String {
    let title = escape(&card.title);
    let description = escape(&card.description);
    let mut out = html.to_string();
    for (attr, name, value) in [
        ("property", "og:title", &title),
        ("property", "og:description", &description),
        ("name", "twitter:title", &title),
        ("name", "twitter:description", &description),
        ("name", "description", &description),
    ] {
        out = set_meta(&out, attr, name, value);
    }
    if let Some((path, width, height)) = &card.image {
        let url = escape(&format!("{origin}{path}"));
        out = set_meta(&out, "property", "og:image", &url);
        out = set_meta(&out, "name", "twitter:image", &url);
        out = set_meta(&out, "property", "og:image:width", &width.to_string());
        out = set_meta(&out, "property", "og:image:height", &height.to_string());
    }
    if let (Some(open), Some(close)) = (out.find("<title>"), out.find("</title>"))
        && open < close
    {
        out.replace_range(open + "<title>".len()..close, &title);
    }
    out
}

#[cfg(test)]
#[path = "world_preview_tests.rs"]
mod tests;
