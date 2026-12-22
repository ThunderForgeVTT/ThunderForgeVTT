//! Spec 117: lore an assistant can work through without the database.
//!
//! Six reads, each a tool (`world:read`): an entry by id (US1), a light
//! paged search (US2), a light index filtered by imagery, kind and parent
//! (US5), several entries at once (US6), what changed between revisions
//! (US8) and one section of an entry (US9).
//!
//! Every read takes `worldId` and confines the other ids it takes to that
//! world in its own SQL (research R3, `reach::TOOL_NOT_REACHING`). So an
//! entry hidden from the reader, a deleted one, another world's and a
//! made-up id are answered alike: nothing. Bodies are the reader's
//! (`SecretSight`), so a secret they may not see is never in an answer.

use std::collections::HashMap;

use async_graphql::{
    Context, Enum, Error, ErrorExtensions, Json, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::NaiveDateTime;
use uuid::Uuid;

use crate::auth::lore_visibility::{LoreVisibility, retain_visible_pg};
use crate::auth::viewer::{Viewer, viewer_for};
use crate::graphql::lore_assistant_page::{self, IndexFilter, LightRow};
use crate::graphql::lore_assistant_text;
use crate::graphql::lore_reader::SecretSight;
use crate::graphql::lore_time_place::{LoreDate, LoreMapPin};
use crate::graphql::{app_state, authenticated_user, require_visible_world};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;

/// The most ids [`LoreAssistantQuery::lore_entries_by_ids`] takes at once.
pub const MAX_BATCH: usize = 50;

/// An entry in brief: what it is and where its pictures stand, never its
/// text. Read the text with `loreEntryById`.
#[derive(SimpleObject, Debug, Clone, PartialEq)]
pub struct LoreEntrySummary {
    pub id: Uuid,
    pub world_id: Uuid,
    pub slug: String,
    pub title: String,
    /// A built-in kind's key or a custom kind's id.
    pub kind: Option<String>,
    pub parent_id: Option<Uuid>,
    /// Hidden from players until shown to them.
    pub hidden: bool,
    pub updated_at: NaiveDateTime,
    /// Pass this as `baseRevisionId` to `editLoreEntry`.
    pub current_revision_id: Option<Uuid>,
    pub has_cover: bool,
    pub has_lead: bool,
    pub has_lead_caption: bool,
    pub cover_asset_id: Option<Uuid>,
    pub lead_asset_id: Option<Uuid>,
    /// How many other names the entry answers to.
    pub alias_count: i32,
    /// Search hits only: plain text around the first match.
    pub excerpt: Option<String>,
}

fn caption_set(caption: Option<&str>) -> bool {
    caption.is_some_and(|c| !c.trim().is_empty())
}

fn count(n: i64) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

impl LoreEntrySummary {
    pub fn from_entry(e: &LoreEntry, aliases: i64) -> Self {
        Self {
            id: e.id,
            world_id: e.world_id,
            slug: e.slug.clone(),
            title: e.title.clone(),
            kind: e.kind.clone(),
            parent_id: e.parent_id,
            hidden: e.hidden,
            updated_at: e.updated_at,
            current_revision_id: e.current_revision_id,
            has_cover: e.cover_asset_id.is_some(),
            has_lead: e.lead_asset_id.is_some(),
            has_lead_caption: e.lead_asset_id.is_some() && caption_set(e.lead_caption.as_deref()),
            cover_asset_id: e.cover_asset_id,
            lead_asset_id: e.lead_asset_id,
            alias_count: count(aliases),
            excerpt: None,
        }
    }
}

impl From<LightRow> for LoreEntrySummary {
    fn from(r: LightRow) -> Self {
        Self {
            has_cover: r.cover_asset_id.is_some(),
            has_lead: r.lead_asset_id.is_some(),
            has_lead_caption: r.lead_asset_id.is_some() && caption_set(r.lead_caption.as_deref()),
            id: r.id,
            world_id: r.world_id,
            slug: r.slug,
            title: r.title,
            kind: r.kind,
            parent_id: r.parent_id,
            hidden: r.hidden,
            updated_at: r.updated_at,
            current_revision_id: r.current_revision_id,
            cover_asset_id: r.cover_asset_id,
            lead_asset_id: r.lead_asset_id,
            alias_count: count(r.alias_count),
            excerpt: None,
        }
    }
}

/// A page of entries in brief. Pass `nextCursor` as `after` for the next
/// page; it is null on the last.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreEntrySummaryPage {
    pub nodes: Vec<LoreEntrySummary>,
    pub next_cursor: Option<String>,
}

impl From<lore_assistant_page::Page> for LoreEntrySummaryPage {
    fn from(p: lore_assistant_page::Page) -> Self {
        Self {
            nodes: p.nodes,
            next_cursor: p.next_cursor,
        }
    }
}

/// Several entries in brief, in the order asked; the ids that are not an
/// entry you may read in that world are in `notFound`.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreEntryBatch {
    pub entries: Vec<LoreEntrySummary>,
    pub not_found: Vec<Uuid>,
}

/// Which picture an entry lacks.
#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
pub enum LoreImageryGap {
    /// No cover picture.
    NoCover,
    /// No lead picture beside the opening paragraph.
    NoLead,
    /// A lead picture without a caption.
    LeadWithoutCaption,
}

impl LoreImageryGap {
    pub fn key(self) -> String {
        match self {
            Self::NoCover => "no_cover",
            Self::NoLead => "no_lead",
            Self::LeadWithoutCaption => "lead_without_caption",
        }
        .to_owned()
    }
}

/// An entry as the reader sees it: its Markdown without the secrets they
/// may not see, and everything about it but its rendered HTML.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreEntryText {
    pub id: Uuid,
    pub world_id: Uuid,
    pub slug: String,
    pub title: String,
    /// The Markdown, as this reader may see it.
    pub content: String,
    pub kind: Option<String>,
    pub parent_id: Option<Uuid>,
    pub hidden: bool,
    pub updated_at: NaiveDateTime,
    /// Pass this as `baseRevisionId` to `editLoreEntry`.
    pub current_revision_id: Option<Uuid>,
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
    pub cover_asset_id: Option<Uuid>,
    pub cover_focal_x: f64,
    pub cover_focal_y: f64,
    pub lead_asset_id: Option<Uuid>,
    pub lead_caption: Option<String>,
    /// The kind's infobox fields: `{field key: text}`.
    pub field_values: Json<serde_json::Value>,
    pub date_start: Option<LoreDate>,
    pub date_end: Option<LoreDate>,
    pub map_pin: Option<LoreMapPin>,
}

/// What changed between two texts of one entry, as a unified diff of the
/// Markdown (empty when nothing did).
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreRevisionDiff {
    pub lore_entry_id: Uuid,
    pub from_revision_id: Uuid,
    /// Null when compared with the entry's current text.
    pub to_revision_id: Option<Uuid>,
    pub diff: String,
}

/// A heading of an entry, for `loreEntrySection`.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct LoreHeading {
    pub text: String,
    pub level: i32,
    /// The heading's id on the rendered page (`h-…`).
    pub anchor: String,
}

/// One section of an entry: from its heading to the next heading of the
/// same or a higher level, its sub-sections included.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreEntrySection {
    pub lore_entry_id: Uuid,
    pub current_revision_id: Option<Uuid>,
    pub found: bool,
    pub heading: Option<String>,
    pub level: Option<i32>,
    pub anchor: Option<String>,
    /// The section's Markdown, heading line included; null when not found.
    pub markdown: Option<String>,
    /// Every heading of the entry, when the one asked for was not found.
    pub headings: Vec<LoreHeading>,
}

pub(crate) fn refused(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(message.into()).extend_with(move |_, ext| ext.set("code", code))
}

fn database(_: sqlx::Error) -> Error {
    Error::new("Failed to read lore")
}

/// How many aliases each of `ids` has.
pub async fn alias_counts_pg(
    conn: &mut sqlx::PgConnection,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, i64>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT lore_entry_id, count(*) AS "n!" FROM world_lore_aliases
           WHERE lore_entry_id = ANY($1) GROUP BY lore_entry_id"#,
        ids
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().map(|r| (r.lore_entry_id, r.n)).collect())
}

/// The caller's view of the world, once they are shown to be in it.
async fn reader(ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<Viewer> {
    let state = app_state(ctx)?;
    let user = authenticated_user(ctx)?;
    require_visible_world(state, user.user_id, user.is_admin, world_id).await?;
    viewer_for(ctx, world_id).await
}

/// `ids` of `world_id` this viewer may read, as rows, on `conn`.
pub(crate) async fn readable_entries_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    ids: &[Uuid],
) -> GraphQLResult<Vec<LoreEntry>> {
    let rows: Vec<LoreEntry> = crate::graphql::queries::lore::lore_entries_by_ids(conn, ids)
        .await
        .map_err(database)?
        .into_iter()
        .filter(|e| e.world_id == world_id)
        .collect();
    let rows =
        crate::moderation::filter_visible_on(conn, "world_lore_entry", rows, |e| e.id).await?;
    retain_visible_pg(conn, viewer, world_id, rows, |e: &LoreEntry| {
        LoreVisibility::from(e)
    })
    .await
    .map_err(database)
}

/// One readable entry and this reader's text of it.
pub(crate) async fn readable_text_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    id: Uuid,
) -> GraphQLResult<Option<(LoreEntry, SecretSight)>> {
    let Some(entry) = readable_entries_pg(conn, viewer, world_id, &[id])
        .await?
        .pop()
    else {
        return Ok(None);
    };
    let sight = SecretSight::for_viewer_pg(conn, &viewer, world_id).await;
    Ok(Some((entry, sight)))
}

/// An entry's infobox values as this reader may see them: whoever does not
/// run the world loses the Game Master's fields, and any value the kind no
/// longer asks for (treated as the Game Master's, as `infobox` does).
async fn fields_in_sight_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    entry: &LoreEntry,
) -> GraphQLResult<serde_json::Value> {
    if viewer.runs_world_pg(conn, entry.world_id).await {
        return Ok(entry.field_values.clone());
    }
    let kind = match &entry.kind {
        Some(key) => crate::lore_kinds::kind_in_world_pg(conn, entry.world_id, key)
            .await
            .map_err(database)?,
        None => None,
    };
    let seen = crate::lore_kinds::values_with_sight(kind.as_ref(), &entry.field_values)
        .into_iter()
        .filter(|(_, _, gm_only)| !gm_only)
        .map(|(key, text, _)| (key, serde_json::Value::String(text)))
        .collect();
    Ok(serde_json::Value::Object(seen))
}

#[derive(Default)]
pub struct LoreAssistantQuery;

#[Object]
impl LoreAssistantQuery {
    /// One lore entry by its id, as you may see it: its Markdown (`content`,
    /// without secrets you may not see), title, slug, kind, parent, aliases,
    /// tags, hidden flag, imagery, infobox fields, dates and map pin, and
    /// `currentRevisionId` to edit it with `editLoreEntry`. Ids come from
    /// every other lore tool (search hits, the index, relationships,
    /// mentions). Null when there is no entry by that id in that world that
    /// you may read.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_entry_by_id(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        id: Uuid,
    ) -> GraphQLResult<Option<LoreEntryText>> {
        let viewer = reader(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let Some((e, sight)) = readable_text_pg(&mut conn, viewer, world_id, id).await? else {
            return Ok(None);
        };
        let field_values = fields_in_sight_pg(&mut conn, viewer, &e).await?;
        let aliases = crate::graphql::lore_wiki::aliases_of(&mut conn, id)
            .await
            .map_err(database)?
            .into_iter()
            .map(|a| a.alias)
            .collect();
        let tags = crate::graphql::mutations_lore_tree::tags_for_entry_pg(&mut conn, id)
            .await
            .map_err(database)?;
        drop(conn);
        let map_pin = crate::graphql::lore_time_place::pin_of(ctx, id).await?;
        Ok(Some(LoreEntryText {
            content: sight.content(e.id, &e.content),
            id: e.id,
            world_id: e.world_id,
            slug: e.slug,
            title: e.title,
            kind: e.kind,
            parent_id: e.parent_id,
            hidden: e.hidden,
            updated_at: e.updated_at,
            current_revision_id: e.current_revision_id,
            aliases,
            tags,
            cover_asset_id: e.cover_asset_id,
            cover_focal_x: f64::from(e.cover_focal_x),
            cover_focal_y: f64::from(e.cover_focal_y),
            lead_asset_id: e.lead_asset_id,
            lead_caption: e.lead_caption,
            field_values: Json(field_values),
            date_start: LoreDate::from_parts(
                e.date_start_year,
                e.date_start_month,
                e.date_start_day,
            ),
            date_end: LoreDate::from_parts(e.date_end_year, e.date_end_month, e.date_end_day),
            map_pin,
        }))
    }

    /// Search a world's lore: entries whose title or text contains `query`
    /// (case ignored), most recently changed first, a page at a time (20 by
    /// default, `first` up to 50). Each hit is brief, with an excerpt around
    /// the match; read the text of the ones you need with `loreEntryById`.
    /// Pass `nextCursor` as `after` for the next page.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn search_lore_entries(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        query: String,
        first: Option<i32>,
        after: Option<String>,
    ) -> GraphQLResult<LoreEntrySummaryPage> {
        let viewer = reader(ctx, world_id).await?;
        let state = app_state(ctx)?;
        lore_assistant_page::search_page(state, viewer, world_id, &query, first, after.as_deref())
            .await
            .map(Into::into)
    }

    /// A world's lore entries in brief, by title, a page at a time: every
    /// entry, or only those lacking a picture (`imagery`), of one `kind`,
    /// or directly under one `parentId`, in any combination. Use it to find
    /// what still needs work. Pass `nextCursor` as `after` for the next page.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_entry_index(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        imagery: Option<LoreImageryGap>,
        kind: Option<String>,
        parent_id: Option<Uuid>,
        first: Option<i32>,
        after: Option<String>,
    ) -> GraphQLResult<LoreEntrySummaryPage> {
        let viewer = reader(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let filter = IndexFilter {
            imagery,
            kind,
            parent_id,
        };
        lore_assistant_page::index_page(state, viewer, world_id, filter, first, after.as_deref())
            .await
            .map(Into::into)
    }

    /// Up to 50 entries in brief, by id, in one call: title, slug, kind,
    /// hidden flag, current revision, imagery and alias count, never the
    /// text. Ids that are not an entry you may read in that world come back
    /// in `notFound`.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_entries_by_ids(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        ids: Vec<Uuid>,
    ) -> GraphQLResult<LoreEntryBatch> {
        let mut asked: Vec<Uuid> = Vec::with_capacity(ids.len());
        for id in ids {
            if !asked.contains(&id) {
                asked.push(id);
            }
        }
        if asked.len() > MAX_BATCH {
            return Err(refused(
                "TOO_MANY_IDS",
                format!("At most {MAX_BATCH} ids at once; split the list."),
            ));
        }
        let viewer = reader(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let rows = light_rows_by_ids_pg(&mut conn, world_id, &asked)
            .await
            .map_err(database)?;
        let rows =
            crate::moderation::filter_visible_on(&mut conn, "world_lore_entry", rows, |r| r.id)
                .await?;
        let rows = retain_visible_pg(&mut conn, viewer, world_id, rows, |r| LoreVisibility {
            id: r.id,
            hidden: r.hidden,
        })
        .await
        .map_err(database)?;
        let mut found: HashMap<Uuid, LightRow> = rows.into_iter().map(|r| (r.id, r)).collect();
        let mut entries = Vec::new();
        let mut not_found = Vec::new();
        for id in asked {
            match found.remove(&id) {
                Some(row) => entries.push(LoreEntrySummary::from(row)),
                None => not_found.push(id),
            }
        }
        Ok(LoreEntryBatch { entries, not_found })
    }

    /// What changed in an entry between two of its revisions, or between one
    /// revision and the current text (leave `toRevisionId` out), as a
    /// unified diff of the Markdown. Revision ids come from
    /// `loreEntryRevisions`; both must belong to the same entry.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_revision_diff(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        from_revision_id: Uuid,
        to_revision_id: Option<Uuid>,
    ) -> GraphQLResult<Option<LoreRevisionDiff>> {
        let viewer = reader(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let wanted: Vec<Uuid> = std::iter::once(from_revision_id)
            .chain(to_revision_id)
            .collect();
        let revisions = sqlx::query!(
            "SELECT r.id, r.lore_entry_id, r.content_markdown
             FROM world_lore_revisions r
             JOIN world_lore_entries e ON e.id = r.lore_entry_id
             WHERE r.id = ANY($1) AND e.world_id = $2",
            &wanted,
            world_id,
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(database)?;
        let text_of = |id: Uuid| revisions.iter().find(|r| r.id == id);
        let Some(from) = text_of(from_revision_id) else {
            return Ok(None);
        };
        let to = match to_revision_id {
            Some(id) => match text_of(id) {
                Some(to) => Some(to),
                None => return Ok(None),
            },
            None => None,
        };
        if to.is_some_and(|to| to.lore_entry_id != from.lore_entry_id) {
            return Err(refused(
                "BAD_REQUEST",
                "Those revisions belong to two different entries; compare revisions of one entry.",
            ));
        }
        let entry_id = from.lore_entry_id;
        let Some((entry, sight)) = readable_text_pg(&mut conn, viewer, world_id, entry_id).await?
        else {
            return Ok(None);
        };
        let old = sight.content(entry_id, &from.content_markdown);
        let (new, new_label) = match to {
            Some(to) => (
                sight.content(entry_id, &to.content_markdown),
                format!("revision {}", to.id),
            ),
            None => (
                sight.content(entry_id, &entry.content),
                "current".to_owned(),
            ),
        };
        Ok(Some(LoreRevisionDiff {
            lore_entry_id: entry_id,
            from_revision_id,
            to_revision_id,
            diff: lore_assistant_text::unified_diff(
                &old,
                &new,
                &format!("revision {from_revision_id}"),
                &new_label,
            ),
        }))
    }

    /// One section of an entry, by its heading's text (case ignored) or its
    /// anchor (`h-…`, as on the rendered page): the Markdown from that
    /// heading to the next heading of the same or a higher level. For long
    /// entries, instead of reading the whole text. When the heading is not
    /// found, `headings` lists the entry's headings to choose from.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_entry_section(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        lore_entry_id: Uuid,
        heading: Option<String>,
        anchor: Option<String>,
    ) -> GraphQLResult<Option<LoreEntrySection>> {
        let wanted = match (heading, anchor) {
            (Some(text), None) => lore_assistant_text::Wanted::Text(text),
            (None, Some(anchor)) => lore_assistant_text::Wanted::Anchor(anchor),
            _ => {
                return Err(refused(
                    "BAD_REQUEST",
                    "Name the section by exactly one of `heading` or `anchor`.",
                ));
            }
        };
        let viewer = reader(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let Some((entry, sight)) =
            readable_text_pg(&mut conn, viewer, world_id, lore_entry_id).await?
        else {
            return Ok(None);
        };
        drop(conn);
        let content = sight.content(entry.id, &entry.content);
        // Spec 127 (T045): too large to parse for headings; say so.
        if content.len() > crate::markdown::bounds::MAX_MARKDOWN_BYTES {
            let too_large = crate::markdown::bounds::TooLarge {
                bytes: content.len(),
            };
            return Err(refused("TOO_LARGE", too_large.to_string()));
        }
        let found = lore_assistant_text::section(&content, &wanted).map_err(|anchors| {
            refused(
                "SECTION_AMBIGUOUS",
                format!(
                    "More than one heading reads that way; ask by anchor: {}.",
                    anchors.join(", ")
                ),
            )
        })?;
        let base = LoreEntrySection {
            lore_entry_id,
            current_revision_id: entry.current_revision_id,
            found: false,
            heading: None,
            level: None,
            anchor: None,
            markdown: None,
            headings: Vec::new(),
        };
        Ok(Some(match found {
            Some(s) => LoreEntrySection {
                found: true,
                heading: Some(s.heading.text),
                level: Some(s.heading.level),
                anchor: Some(s.heading.anchor),
                markdown: Some(s.markdown),
                ..base
            },
            None => LoreEntrySection {
                headings: lore_assistant_text::headings(&content),
                ..base
            },
        }))
    }
}

/// [`LightRow`]s of `ids` in `world_id`.
async fn light_rows_by_ids_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<LightRow>, sqlx::Error> {
    sqlx::query_as!(
        LightRow,
        r#"SELECT e.id, e.world_id, e.slug, e.title, e.kind, e.parent_id, e.hidden,
                  e.updated_at, e.current_revision_id, e.cover_asset_id, e.lead_asset_id,
                  e.lead_caption,
                  (SELECT count(*) FROM world_lore_aliases a
                   WHERE a.lore_entry_id = e.id) AS "alias_count!"
           FROM world_lore_entries e
           WHERE e.world_id = $1 AND e.id = ANY($2)"#,
        world_id,
        ids,
    )
    .fetch_all(&mut *conn)
    .await
}

#[cfg(test)]
#[path = "lore_assistant_tests.rs"]
mod tests;
