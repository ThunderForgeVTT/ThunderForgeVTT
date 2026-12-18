//! Spec 117 (research R4): the light, paged lists assistants walk a world's
//! lore with: search (US2) and the index (US5).
//!
//! Both page by keyset, so a cursor stays good while entries change, and
//! both filter what the reader may see after SQL (moderation, hidden
//! entries, secrets). A page is therefore filled by reading candidates in
//! key order, a chunk at a time, until it is full or the rows run out; the
//! cursor is the key of the last item returned, so nothing is repeated or
//! skipped.

use async_graphql::{Error, ErrorExtensions, Result as GraphQLResult};
use base64::Engine;
use chrono::NaiveDateTime;
use uuid::Uuid;

use crate::auth::lore_visibility::{LoreVisibility, retain_visible_pg};
use crate::auth::viewer::Viewer;
use crate::graphql::lore_assistant::{LoreEntrySummary, LoreImageryGap, alias_counts_pg};
use crate::graphql::lore_destination::{excerpt_around, ilike_pattern, plain_text};
use crate::graphql::lore_reader::SecretSight;
use crate::models::LoreEntry;
use crate::state::AppState;

/// A page's default size, and the most a page may hold.
pub const DEFAULT_PAGE: i32 = 20;
pub const MAX_PAGE: i32 = 50;
/// Candidates read per round while a page fills.
const CHUNK: i64 = 100;

/// `first`, clamped to 1..=[`MAX_PAGE`].
pub fn page_size(first: Option<i32>) -> usize {
    usize::try_from(first.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE)).unwrap_or(20)
}

fn bad_cursor() -> Error {
    Error::new("That cursor is not one this list gave out: start again without `after`.")
        .extend_with(|_, ext| ext.set("code", "BAD_REQUEST"))
}

fn encode(text: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text)
}

fn decode(cursor: &str) -> GraphQLResult<String> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(cursor)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(bad_cursor)
}

/// Search's key: `updated_at` (microseconds) and id, newest first.
pub fn search_cursor(updated_at: NaiveDateTime, id: Uuid) -> String {
    encode(&format!(
        "s:{}:{id}",
        updated_at.and_utc().timestamp_micros()
    ))
}

pub fn parse_search_cursor(cursor: &str) -> GraphQLResult<(NaiveDateTime, Uuid)> {
    let text = decode(cursor)?;
    let mut parts = text.splitn(3, ':');
    let (Some("s"), Some(micros), Some(id)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(bad_cursor());
    };
    let micros: i64 = micros.parse().map_err(|_| bad_cursor())?;
    let at = chrono::DateTime::from_timestamp_micros(micros)
        .ok_or_else(bad_cursor)?
        .naive_utc();
    Ok((at, Uuid::parse_str(id).map_err(|_| bad_cursor())?))
}

/// The index's key: the title, lower-cased, and the id.
pub fn index_cursor(title: &str, id: Uuid) -> String {
    encode(&format!("i:{id}:{}", title.to_lowercase()))
}

pub fn parse_index_cursor(cursor: &str) -> GraphQLResult<(String, Uuid)> {
    let text = decode(cursor)?;
    let mut parts = text.splitn(3, ':');
    let (Some("i"), Some(id), Some(title)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(bad_cursor());
    };
    Ok((
        title.to_owned(),
        Uuid::parse_str(id).map_err(|_| bad_cursor())?,
    ))
}

/// One page of light items and the cursor after it.
pub struct Page {
    pub nodes: Vec<LoreEntrySummary>,
    pub next_cursor: Option<String>,
}

fn database(_: sqlx::Error) -> Error {
    Error::new("Failed to read lore")
}

/// US2: entries whose title or body (as the reader sees it) holds `query`,
/// most recently changed first, a page at a time.
pub async fn search_page(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    query: &str,
    first: Option<i32>,
    after: Option<&str>,
) -> GraphQLResult<Page> {
    let size = page_size(first);
    let mut key = after.map(parse_search_cursor).transpose()?;
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(Page {
            nodes: Vec::new(),
            next_cursor: None,
        });
    }
    let pattern = ilike_pattern(query);
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let sight = SecretSight::for_viewer_pg(&mut conn, &viewer, world_id).await;
    let mut hits: Vec<(LoreEntry, String)> = Vec::new();
    let mut more = false;
    'fill: loop {
        let (key_at, key_id) = key.unzip();
        let rows = sqlx::query_as!(
            LoreEntry,
            "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                    created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                    cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                    date_start_year, date_start_month, date_start_day, date_end_year,
                    date_end_month, date_end_day
             FROM world_lore_entries
             WHERE world_id = $1 AND (title ILIKE $2 OR content ILIKE $2)
               AND ($3::timestamp IS NULL OR (updated_at, id) < ($3, $4::uuid))
             ORDER BY updated_at DESC, id DESC
             LIMIT $5",
            world_id,
            pattern,
            key_at,
            key_id,
            CHUNK,
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(database)?;
        let exhausted = i64::try_from(rows.len()).unwrap_or(0) < CHUNK;
        key = rows.last().map(|e| (e.updated_at, e.id));
        let rows =
            crate::moderation::filter_visible_on(&mut conn, "world_lore_entry", rows, |e| e.id)
                .await?;
        let rows = retain_visible_pg(&mut conn, viewer, world_id, rows, |e: &LoreEntry| {
            LoreVisibility::from(e)
        })
        .await
        .map_err(database)?;
        for entry in rows {
            let content = sight.content(entry.id, &entry.content);
            let found = entry.title.to_lowercase().contains(&needle)
                || content.to_lowercase().contains(&needle);
            if !found {
                continue;
            }
            if hits.len() == size {
                more = true;
                break 'fill;
            }
            let excerpt = excerpt_around(&plain_text(&content), query);
            hits.push((entry, excerpt));
        }
        if exhausted {
            break;
        }
    }
    let ids: Vec<Uuid> = hits.iter().map(|(e, _)| e.id).collect();
    let counts = alias_counts_pg(&mut conn, &ids).await.map_err(database)?;
    let next_cursor = more
        .then(|| hits.last().map(|(e, _)| search_cursor(e.updated_at, e.id)))
        .flatten();
    let nodes = hits
        .into_iter()
        .map(|(entry, excerpt)| {
            let aliases = counts.get(&entry.id).copied().unwrap_or(0);
            LoreEntrySummary {
                excerpt: Some(excerpt),
                ..LoreEntrySummary::from_entry(&entry, aliases)
            }
        })
        .collect();
    Ok(Page { nodes, next_cursor })
}

/// A light row of the index: everything a summary needs, no body.
pub struct LightRow {
    pub id: Uuid,
    pub world_id: Uuid,
    pub slug: String,
    pub title: String,
    pub kind: Option<String>,
    pub parent_id: Option<Uuid>,
    pub hidden: bool,
    pub updated_at: NaiveDateTime,
    pub current_revision_id: Option<Uuid>,
    pub cover_asset_id: Option<Uuid>,
    pub lead_asset_id: Option<Uuid>,
    pub lead_caption: Option<String>,
    pub alias_count: i64,
}

/// The filters of [`index_page`].
#[derive(Default, Clone)]
pub struct IndexFilter {
    pub imagery: Option<LoreImageryGap>,
    pub kind: Option<String>,
    pub parent_id: Option<Uuid>,
}

/// US5: the world's entries by title, filtered, a page at a time.
pub async fn index_page(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    filter: IndexFilter,
    first: Option<i32>,
    after: Option<&str>,
) -> GraphQLResult<Page> {
    let size = page_size(first);
    let mut key = after.map(parse_index_cursor).transpose()?;
    let gap = filter.imagery.map(LoreImageryGap::key);
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let mut kept: Vec<LightRow> = Vec::new();
    let mut more = false;
    'fill: loop {
        let (key_title, key_id) = key.clone().unzip();
        let rows = sqlx::query_as!(
            LightRow,
            r#"SELECT e.id, e.world_id, e.slug, e.title, e.kind, e.parent_id, e.hidden,
                      e.updated_at, e.current_revision_id, e.cover_asset_id, e.lead_asset_id,
                      e.lead_caption,
                      (SELECT count(*) FROM world_lore_aliases a
                       WHERE a.lore_entry_id = e.id) AS "alias_count!"
               FROM world_lore_entries e
               WHERE e.world_id = $1
                 AND ($2::text IS NULL OR e.kind = $2)
                 AND ($3::uuid IS NULL OR e.parent_id = $3)
                 AND ($4::text IS NULL
                      OR ($4 = 'no_cover' AND e.cover_asset_id IS NULL)
                      OR ($4 = 'no_lead' AND e.lead_asset_id IS NULL)
                      OR ($4 = 'lead_without_caption' AND e.lead_asset_id IS NOT NULL
                          AND coalesce(trim(e.lead_caption), '') = ''))
                 AND ($5::text IS NULL OR (lower(e.title), e.id) > ($5, $6::uuid))
               ORDER BY lower(e.title), e.id
               LIMIT $7"#,
            world_id,
            filter.kind,
            filter.parent_id,
            gap,
            key_title,
            key_id,
            CHUNK,
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(database)?;
        let exhausted = i64::try_from(rows.len()).unwrap_or(0) < CHUNK;
        key = rows.last().map(|r| (r.title.to_lowercase(), r.id));
        let rows =
            crate::moderation::filter_visible_on(&mut conn, "world_lore_entry", rows, |r| r.id)
                .await?;
        let rows = retain_visible_pg(&mut conn, viewer, world_id, rows, |r| LoreVisibility {
            id: r.id,
            hidden: r.hidden,
        })
        .await
        .map_err(database)?;
        for row in rows {
            if kept.len() == size {
                more = true;
                break 'fill;
            }
            kept.push(row);
        }
        if exhausted {
            break;
        }
    }
    let next_cursor = more
        .then(|| kept.last().map(|r| index_cursor(&r.title, r.id)))
        .flatten();
    Ok(Page {
        nodes: kept.into_iter().map(LoreEntrySummary::from).collect(),
        next_cursor,
    })
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn cursors_round_trip_and_refuse_strangers() {
        let id = Uuid::new_v4();
        let at = chrono::DateTime::from_timestamp_micros(1_765_000_000_123_456)
            .unwrap()
            .naive_utc();
        assert_eq!(
            parse_search_cursor(&search_cursor(at, id)).unwrap(),
            (at, id)
        );
        assert_eq!(
            parse_index_cursor(&index_cursor("The: Tower", id)).unwrap(),
            ("the: tower".to_owned(), id)
        );
        assert!(parse_search_cursor(&index_cursor("x", id)).is_err());
        assert!(parse_index_cursor("not a cursor!").is_err());
    }

    #[test]
    fn a_page_holds_twenty_by_default_and_fifty_at_most() {
        assert_eq!(page_size(None), 20);
        assert_eq!(page_size(Some(500)), 50);
        assert_eq!(page_size(Some(0)), 1);
    }
}
