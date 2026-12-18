//! Spec 105 US2: what the lore destination asks of the server beyond the
//! lore wiki's own reads. Searching titles and bodies (FR-008), and the Game
//! Master hiding an entry or showing it again (FR-009, R4).
//!
//! Search answers only with entries the viewer may see: a hidden entry is not
//! a hit, and nothing of its text reaches an excerpt.

use async_graphql::{Error, Result as GraphQLResult, SimpleObject};
use sqlx::Connection;
use uuid::Uuid;

use crate::auth::lore_visibility::{lore_not_found, retain_visible_lore};
use crate::auth::viewer::Viewer;
use crate::auth::world_membership::is_dm_of_world;
use crate::graphql::require_visible_world;
use crate::graphql::types::GraphQLLoreEntry;
use crate::models::LoreEntry;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

/// The most hits one search returns (FR-008).
pub const MAX_SEARCH_HITS: usize = 50;
/// How many characters of the body an excerpt shows.
pub const EXCERPT_CHARS: usize = 160;
/// Rows read before visibility is applied: enough that a world with many
/// hidden matches still fills a page of hits.
const SEARCH_CANDIDATES: i64 = 400;

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "LoreSearchHit")]
pub struct GraphQLLoreSearchHit {
    pub entry: GraphQLLoreEntry,
    /// Plain text from the body, around the first match; the opening of the
    /// body when only the title matched.
    pub excerpt: String,
}

/// Markdown as a reader sees it, for an excerpt: `[[Title|shown]]` as
/// "shown", links as their text, and no markup characters or images.
pub fn plain_text(markdown: &str) -> String {
    static WIKI: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\[\[([^\]|]+)(?:\|([^\]]+))?\]\]").expect("wiki link pattern")
    });
    static IMAGE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"!\[[^\]]*\]\([^)]*\)").expect("image pattern")
    });
    static LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\[([^\]]*)\]\([^)]*\)").expect("link pattern")
    });
    // Spec 108: block fences (`:::letter`, `:::`) are no words.
    static FENCE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?m)^:::.*$").expect("fence pattern"));
    let markdown = FENCE.replace_all(markdown, "");
    let text = WIKI.replace_all(&markdown, |caps: &regex::Captures| {
        caps.get(2)
            .unwrap_or_else(|| caps.get(1).expect("title"))
            .as_str()
            .to_string()
    });
    let text = IMAGE.replace_all(&text, "");
    let text = LINK.replace_all(&text, "$1");
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, '#' | '*' | '_' | '`' | '>' | '~'))
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// About `EXCERPT_CHARS` characters of `text` around the first
/// case-insensitive occurrence of `query`, with an ellipsis on each cut side.
pub fn excerpt_around(text: &str, query: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= EXCERPT_CHARS {
        return text.to_string();
    }
    let lower: Vec<char> = text.to_lowercase().chars().collect();
    let needle: Vec<char> = query.trim().to_lowercase().chars().collect();
    // `to_lowercase` can change a string's length; only trust a position
    // found in a lowered text as long as the original.
    let found = if lower.len() == chars.len() && !needle.is_empty() {
        lower
            .windows(needle.len())
            .position(|window| window == needle.as_slice())
    } else {
        None
    };
    let start = match found {
        Some(at) => at.saturating_sub(EXCERPT_CHARS / 3),
        None => 0,
    }
    .min(chars.len() - EXCERPT_CHARS);
    let end = start + EXCERPT_CHARS;
    let mut excerpt: String = chars[start..end].iter().collect();
    excerpt = excerpt.trim().to_string();
    if start > 0 {
        excerpt.insert(0, '…');
    }
    if end < chars.len() {
        excerpt.push('…');
    }
    excerpt
}

pub(crate) fn ilike_pattern(query: &str) -> String {
    let escaped = query
        .trim()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// Testable core of `LoreQuery::search_lore`: the visible entries whose
/// title or body contains `query`, recently changed first, at most
/// [`MAX_SEARCH_HITS`], each with its excerpt.
pub async fn search_lore_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    query: &str,
) -> GraphQLResult<Vec<(LoreEntry, String)>> {
    require_visible_world(state, viewer.user_id, viewer.is_admin, world_id).await?;
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let pattern = ilike_pattern(query);
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let rows = sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries
         WHERE world_id = $1 AND (title ILIKE $2 OR content ILIKE $2)
         ORDER BY updated_at DESC
         LIMIT $3",
        world_id,
        pattern,
        SEARCH_CANDIDATES,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to search lore"))?;
    drop(conn);

    // Spec 015: a disabled entry is no hit at all, as in every list.
    let rows = crate::moderation::filter_visible(state, "world_lore_entry", rows, |e| e.id).await?;
    let rows = retain_visible_lore(state, viewer, world_id, rows).await?;
    // Spec 108 (FR-028): match and excerpt only the words this reader may
    // see; an entry found only by a secret's words is no hit for them.
    let sight = {
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        crate::graphql::lore_reader::SecretSight::for_viewer_pg(&mut conn, &viewer, world_id).await
    };
    let needle = query.trim().to_lowercase();
    Ok(rows
        .into_iter()
        .filter_map(|entry| {
            let content = sight.content(entry.id, &entry.content);
            let found = entry.title.to_lowercase().contains(&needle)
                || content.to_lowercase().contains(&needle);
            found.then(|| {
                let excerpt = excerpt_around(&plain_text(&content), query);
                (entry, excerpt)
            })
        })
        .take(MAX_SEARCH_HITS)
        .collect())
}

/// Testable core of `LoreMutation::set_lore_entry_hidden`: the Game Master
/// hides an entry from players, or shows it again (R4). An entry the caller
/// may not run reads as missing.
pub async fn set_lore_entry_hidden_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    lore_entry_id: Uuid,
    hidden: bool,
) -> GraphQLResult<LoreEntry> {
    let world_id = {
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        sqlx::query_scalar!(
            "SELECT world_id FROM world_lore_entries WHERE id = $1",
            lore_entry_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(|_| Error::new("Failed to load lore entry"))?
        .ok_or_else(lore_not_found)?
    };
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(lore_not_found());
    }
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let mut tx = conn
        .begin()
        .await
        .map_err(|_| Error::new("Failed to update lore entry"))?;
    refuse_if_paused_pg(&mut tx, world_id)
        .await
        .map_err(Error::from)?;
    let entry = sqlx::query_as!(
        LoreEntry,
        "UPDATE world_lore_entries SET hidden = $2 WHERE id = $1
         RETURNING id, world_id, title, slug, content, current_revision_id, created_by,
                   created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                   cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                   date_start_year, date_start_month, date_start_day, date_end_year,
                   date_end_month, date_end_day",
        lore_entry_id,
        hidden,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| Error::new("Failed to update lore entry"))?;
    tx.commit()
        .await
        .map_err(|_| Error::new("Failed to update lore entry"))?;
    // Spec 113: players who could see it until now hear that it changed (and
    // so that it is gone); showing it is news to them too. Either way the id
    // was theirs to know, so the event is not GM-only.
    crate::lore_events::announce_lore_changed_pg(
        &mut conn,
        world_id,
        crate::lore_events::LoreChange::Entry {
            id: lore_entry_id,
            gm_only: false,
        },
        user_id,
    )
    .await;
    Ok(entry)
}

#[cfg(test)]
#[path = "lore_destination_tests.rs"]
mod tests;
