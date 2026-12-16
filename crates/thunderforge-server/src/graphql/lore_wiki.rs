//! Spec 108 US2: lore works like a wiki.
//!
//! Aliases (other names a link may use), previews of a link's target, the
//! Game Master's upkeep views (wanted titles, orphans, stale drafts,
//! duplicate titles), and unlinked mentions with the one-step fix that
//! makes them links. Structure the reader's own entry list already holds
//! (breadcrumbs, children, indexes) is built on the page (research R5);
//! anything here that reads other entries' words reads them as the caller
//! may see them.

use std::collections::{BTreeMap, HashSet};

use async_graphql::{
    Context, Error, ErrorExtensions, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::{Duration, Utc};
use sqlx::Connection;
use uuid::Uuid;

use crate::auth::lore_permissions::require_lore_permission;
use crate::auth::viewer::Viewer;
use crate::graphql::lore_imagery::LoreImage;
use crate::graphql::lore_reader::SecretSight;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::links::{LinkReader, resolve_title_pg};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

/// Longest alias, in characters.
pub const MAX_ALIAS_CHARS: usize = 120;
/// How long a hidden draft may sit untouched before upkeep lists it.
pub const STALE_DRAFT_DAYS: i64 = 30;
/// How much of an entry a link's preview shows, in characters.
pub const PREVIEW_CHARS: usize = 240;
/// How much of the sentence around a mention is shown, each side.
const MENTION_CONTEXT_CHARS: usize = 120;

/// Another name for a lore entry.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "LoreAlias")]
pub struct GraphQLLoreAlias {
    pub id: Uuid,
    pub alias: String,
}

/// What a reader sees of a link's target before following it.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreLinkPreview {
    pub lore_entry_id: Uuid,
    pub title: String,
    pub excerpt: String,
    pub cover: Option<LoreImage>,
}

/// A title links ask for that no entry or alias has yet.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreWantedTitle {
    pub title: String,
    pub asked_by: Vec<GraphQLLoreEntry>,
}

/// Entries sharing one title.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreDuplicateTitle {
    pub title: String,
    pub entries: Vec<GraphQLLoreEntry>,
}

/// The Game Master's view of what a world's lore needs.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreUpkeep {
    pub wanted: Vec<LoreWantedTitle>,
    /// Entries nothing links to and that link to nothing.
    pub orphans: Vec<GraphQLLoreEntry>,
    /// Hidden drafts not edited for 30 days.
    pub stale_drafts: Vec<GraphQLLoreEntry>,
    pub duplicate_titles: Vec<LoreDuplicateTitle>,
}

/// An entry naming another without linking to it.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreMention {
    pub source_entry: GraphQLLoreEntry,
    /// Which unlinked mention in the source's text, counting from 0.
    pub occurrence: i32,
    pub sentence: String,
    pub expected_revision_id: Option<Uuid>,
}

#[derive(async_graphql::InputObject, Debug, Clone)]
pub struct LinkLoreMentionInput {
    pub source_entry_id: Uuid,
    pub target_entry_id: Uuid,
    pub occurrence: i32,
    pub expected_current_revision_id: Option<Uuid>,
}

fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

fn not_found() -> Error {
    Error::new("lore entry not found").extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
}

// ---------------------------------------------------------------------------
// Mentions: pure text work, tested on its own.

/// Byte ranges of `text` that are not prose a mention may be found in:
/// code (fenced and inline), `[[links]]`, Markdown links and images, and
/// block fences.
fn masked_ranges(text: &str) -> Vec<(usize, usize)> {
    static INLINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"`[^`\n]*`|\[\[[^\]]*\]\]|!?\[[^\]\n]*\]\([^)\n]*\)")
            .expect("masked pattern")
    });
    let mut ranges: Vec<(usize, usize)> = INLINE
        .find_iter(text)
        .map(|m| (m.start(), m.end()))
        .collect();
    let mut offset = 0;
    let mut fence_start: Option<usize> = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let is_fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
        match (fence_start, is_fence) {
            (None, true) => fence_start = Some(offset),
            (Some(start), true) => {
                ranges.push((start, offset + line.len()));
                fence_start = None;
            }
            _ => {}
        }
        if fence_start.is_none() && trimmed.starts_with(":::") {
            ranges.push((offset, offset + line.len()));
        }
        offset += line.len();
    }
    if let Some(start) = fence_start {
        ranges.push((start, text.len()));
    }
    ranges
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Every unlinked mention of any of `names` in `text`, in order, as byte
/// ranges: whole words only, case ignored, never inside code or a link.
pub fn unlinked_mentions(text: &str, names: &[String]) -> Vec<(usize, usize)> {
    let mut names: Vec<&str> = names
        .iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        return Vec::new();
    }
    // Longest first, so "Mother Hesk" wins over "Hesk" at the same place.
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let pattern = format!(
        "(?i){}",
        names
            .iter()
            .map(|n| regex::escape(n))
            .collect::<Vec<_>>()
            .join("|")
    );
    let Ok(found) = regex::Regex::new(&pattern) else {
        return Vec::new();
    };
    let masked = masked_ranges(text);
    found
        .find_iter(text)
        .filter(|m| {
            let before = text[..m.start()].chars().next_back();
            let after = text[m.end()..].chars().next();
            !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
        })
        .filter(|m| !masked.iter().any(|(s, e)| m.start() < *e && m.end() > *s))
        .map(|m| (m.start(), m.end()))
        .collect()
}

/// The sentence around a mention, trimmed to a readable length.
pub fn sentence_around(text: &str, (start, end): (usize, usize)) -> String {
    let stops = ['.', '!', '?', '\n'];
    let from = text[..start]
        .rfind(stops)
        .map(|i| i + 1)
        .unwrap_or(0)
        .max(floor_char(
            text,
            start.saturating_sub(MENTION_CONTEXT_CHARS),
        ));
    let to = text[end..]
        .find(stops)
        .map(|i| end + i + 1)
        .unwrap_or(text.len())
        .min(ceil_char(text, end + MENTION_CONTEXT_CHARS));
    text[from..to]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn floor_char(text: &str, mut i: usize) -> usize {
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_char(text: &str, mut i: usize) -> usize {
    i = i.min(text.len());
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// `text` with its `occurrence`-th unlinked mention made a link, written
/// with the words the author used (any of the names resolves to the
/// entry). `None` when there is no such mention.
pub fn link_mention(text: &str, names: &[String], occurrence: usize) -> Option<String> {
    let (start, end) = *unlinked_mentions(text, names).get(occurrence)?;
    Some(format!(
        "{}[[{}]]{}",
        &text[..start],
        &text[start..end],
        &text[end..]
    ))
}

// ---------------------------------------------------------------------------
// Reads.

async fn entry_names(
    conn: &mut sqlx::PgConnection,
    entry: &LoreEntry,
) -> Result<Vec<String>, sqlx::Error> {
    let mut names = vec![entry.title.clone()];
    names.extend(
        sqlx::query_scalar!(
            "SELECT alias FROM world_lore_aliases WHERE lore_entry_id = $1",
            entry.id
        )
        .fetch_all(&mut *conn)
        .await?,
    );
    Ok(names)
}

/// The aliases of `lore_entry_id`, alphabetical.
pub async fn aliases_of(
    conn: &mut sqlx::PgConnection,
    lore_entry_id: Uuid,
) -> Result<Vec<GraphQLLoreAlias>, sqlx::Error> {
    sqlx::query_as!(
        GraphQLLoreAlias,
        "SELECT id, alias FROM world_lore_aliases WHERE lore_entry_id = $1 ORDER BY alias ASC",
        lore_entry_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// The lore entry with this id, if any.
async fn entry_by_id(
    conn: &mut sqlx::PgConnection,
    lore_entry_id: Uuid,
) -> Result<Option<LoreEntry>, sqlx::Error> {
    Ok(
        crate::graphql::queries::lore::lore_entries_by_ids(conn, &[lore_entry_id])
            .await?
            .pop(),
    )
}

/// Testable core of `loreLinkPreview`: `None` when the reader may not see
/// the entry, so a preview never says more than the link does.
pub async fn lore_link_preview_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    lore_entry_id: Uuid,
) -> GraphQLResult<Option<LoreLinkPreview>> {
    let moderated = crate::moderation::effective_status(state, "world_lore_entry", lore_entry_id)
        .await?
        .is_some();
    if moderated {
        return Ok(None);
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let Some(entry) = entry_by_id(&mut conn, lore_entry_id)
        .await
        .map_err(database)?
        .filter(|entry| entry.world_id == world_id)
    else {
        return Ok(None);
    };
    if !crate::auth::lore_visibility::is_lore_visible_pg(&mut conn, viewer, entry.id)
        .await
        .map_err(database)?
    {
        return Ok(None);
    }
    let sight = SecretSight::for_viewer_pg(&mut conn, &viewer, world_id).await;
    let words =
        crate::graphql::lore_destination::plain_text(&sight.content(entry.id, &entry.content));
    let mut excerpt: String = words.chars().take(PREVIEW_CHARS).collect();
    if words.chars().count() > PREVIEW_CHARS {
        excerpt = excerpt.trim_end().to_string();
        excerpt.push('…');
    }
    let cover = GraphQLLoreEntry::from(entry.clone()).imagery.cover();
    Ok(Some(LoreLinkPreview {
        lore_entry_id: entry.id,
        title: entry.title,
        excerpt,
        cover,
    }))
}

async fn require_runs_world(
    conn: &mut sqlx::PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
) -> GraphQLResult<()> {
    if viewer.runs_world_pg(conn, world_id).await {
        Ok(())
    } else {
        Err(Error::new("Only whoever runs the world sees this")
            .extend_with(|_, ext| ext.set("code", "FORBIDDEN")))
    }
}

/// Testable core of `loreUpkeep`, for whoever runs the world.
pub async fn lore_upkeep_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
) -> GraphQLResult<LoreUpkeep> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    require_runs_world(&mut conn, &viewer, world_id).await?;
    let entries = sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries WHERE world_id = $1
         ORDER BY title ASC",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let ids: Vec<Uuid> = entries.iter().map(|e| e.id).collect();
    let by_id: BTreeMap<Uuid, &LoreEntry> = entries.iter().map(|e| (e.id, e)).collect();

    // Links whose source is one of the world's entries.
    let links = sqlx::query!(
        "SELECT source_lore_entry_id, raw_title, target_kind, target_lore_entry_id
         FROM world_lore_links WHERE source_lore_entry_id = ANY($1)",
        &ids
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let incoming: HashSet<Uuid> = sqlx::query_scalar!(
        "SELECT target_lore_entry_id FROM world_lore_links WHERE target_lore_entry_id = ANY($1)",
        &ids
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?
    .into_iter()
    .flatten()
    .collect();

    // Wanted: unresolved when saved, and still nothing by that name.
    let game_master = LinkReader::game_master();
    let mut wanted: BTreeMap<String, (String, Vec<Uuid>)> = BTreeMap::new();
    let mut linking_out: HashSet<Uuid> = HashSet::new();
    for link in &links {
        let Some(source) = link.source_lore_entry_id else {
            continue;
        };
        if link.target_kind != "unresolved" {
            linking_out.insert(source);
            continue;
        }
        let title = &link.raw_title;
        let key = title.trim().to_lowercase();
        let slot = wanted
            .entry(key)
            .or_insert_with(|| (title.trim().to_string(), Vec::new()));
        if !slot.1.contains(&source) {
            slot.1.push(source);
        }
    }
    let mut wanted_titles = Vec::new();
    for (_, (title, askers)) in wanted {
        if resolve_title_pg(&mut conn, world_id, &title, &game_master)
            .await
            .map_err(database)?
            .is_some()
        {
            continue;
        }
        wanted_titles.push(LoreWantedTitle {
            title,
            asked_by: askers
                .iter()
                .filter_map(|id| by_id.get(id))
                .map(|e| GraphQLLoreEntry::from((*e).clone()))
                .collect(),
        });
    }
    wanted_titles.sort_by_key(|w| std::cmp::Reverse(w.asked_by.len()));

    let orphans = entries
        .iter()
        .filter(|e| !incoming.contains(&e.id) && !linking_out.contains(&e.id))
        .map(|e| GraphQLLoreEntry::from(e.clone()))
        .collect();
    let stale_before = Utc::now().naive_utc() - Duration::days(STALE_DRAFT_DAYS);
    let stale_drafts = entries
        .iter()
        .filter(|e| e.hidden && e.updated_at < stale_before)
        .map(|e| GraphQLLoreEntry::from(e.clone()))
        .collect();
    let mut same: BTreeMap<String, Vec<&LoreEntry>> = BTreeMap::new();
    for entry in &entries {
        same.entry(entry.title.trim().to_lowercase())
            .or_default()
            .push(entry);
    }
    let duplicate_titles = same
        .into_values()
        .filter(|group| group.len() > 1)
        .map(|group| LoreDuplicateTitle {
            title: group[0].title.clone(),
            entries: group
                .into_iter()
                .map(|e| GraphQLLoreEntry::from(e.clone()))
                .collect(),
        })
        .collect();
    Ok(LoreUpkeep {
        wanted: wanted_titles,
        orphans,
        stale_drafts,
        duplicate_titles,
    })
}

/// Testable core of `loreUnlinkedMentions`, for whoever runs the world.
pub async fn lore_unlinked_mentions_impl(
    state: &AppState,
    viewer: Viewer,
    lore_entry_id: Uuid,
) -> GraphQLResult<Vec<LoreMention>> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let target = entry_by_id(&mut conn, lore_entry_id)
        .await
        .map_err(database)?
        .ok_or_else(not_found)?;
    require_runs_world(&mut conn, &viewer, target.world_id).await?;
    let names = entry_names(&mut conn, &target).await.map_err(database)?;
    let others = sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries WHERE world_id = $1 AND id <> $2
         ORDER BY title ASC",
        target.world_id,
        target.id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let mut mentions = Vec::new();
    for source in others {
        for (occurrence, range) in unlinked_mentions(&source.content, &names)
            .into_iter()
            .enumerate()
        {
            mentions.push(LoreMention {
                sentence: sentence_around(&source.content, range),
                occurrence: occurrence as i32,
                expected_revision_id: source.current_revision_id,
                source_entry: GraphQLLoreEntry::from(source.clone()),
            });
        }
    }
    Ok(mentions)
}

// ---------------------------------------------------------------------------
// Writes.

/// Testable core of `addLoreAlias`.
pub async fn add_lore_alias_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    lore_entry_id: Uuid,
    alias: &str,
) -> GraphQLResult<GraphQLLoreAlias> {
    require_lore_permission(
        state,
        user_id,
        is_admin,
        lore_entry_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    let alias = alias.split_whitespace().collect::<Vec<_>>().join(" ");
    if alias.is_empty() || alias.chars().count() > MAX_ALIAS_CHARS {
        return Err(Error::new(format!(
            "an alias needs at least one character and at most {MAX_ALIAS_CHARS}"
        )));
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let mut tx = conn.begin().await.map_err(database)?;
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_lore_entries WHERE id = $1",
        lore_entry_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| not_found())?;
    refuse_if_paused_pg(&mut tx, world_id)
        .await
        .map_err(Error::from)?;
    let lowered = alias.to_lowercase();
    let titled = sqlx::query_scalar!(
        "SELECT title FROM world_lore_entries WHERE world_id = $1",
        world_id
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(database)?
    .into_iter()
    .find(|title| title.trim().to_lowercase() == lowered);
    if let Some(title) = titled {
        return Err(Error::new(format!(
            "\"{title}\" is already an entry's title; an alias may not name another entry"
        )));
    }
    let taken = sqlx::query!(
        "SELECT a.alias, e.title FROM world_lore_aliases a
         INNER JOIN world_lore_entries e ON e.id = a.lore_entry_id
         WHERE a.world_id = $1",
        world_id
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(database)?
    .into_iter()
    .find(|row| row.alias.to_lowercase() == lowered);
    if let Some(row) = taken {
        return Err(Error::new(format!(
            "\"{alias}\" is already an alias of \"{}\"",
            row.title
        )));
    }
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_lore_aliases (id, world_id, lore_entry_id, alias, created_by, created_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
        id,
        world_id,
        lore_entry_id,
        alias,
        user_id,
        Utc::now().naive_utc(),
    )
    .execute(&mut *tx)
    .await
    .map_err(database)?;
    tx.commit().await.map_err(database)?;
    Ok(GraphQLLoreAlias { id, alias })
}

/// Testable core of `removeLoreAlias`.
pub async fn remove_lore_alias_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    alias_id: Uuid,
) -> GraphQLResult<bool> {
    let owner = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let found = sqlx::query!(
            "SELECT lore_entry_id, world_id FROM world_lore_aliases WHERE id = $1",
            alias_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(database)?;
        found
            .map(|row| (row.lore_entry_id, row.world_id))
            .ok_or_else(|| Error::new("alias not found"))?
    };
    require_lore_permission(
        state,
        user_id,
        is_admin,
        owner.0,
        ActorPermissionLevel::Editor,
    )
    .await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    refuse_if_paused_pg(&mut conn, owner.1)
        .await
        .map_err(Error::from)?;
    let gone = sqlx::query!("DELETE FROM world_lore_aliases WHERE id = $1", alias_id)
        .execute(&mut *conn)
        .await
        .map_err(database)?
        .rows_affected();
    Ok(gone > 0)
}

/// Testable core of `linkLoreMention`: the mention becomes a link, saved
/// as a revision of the mentioning entry by whoever runs the world.
pub async fn link_lore_mention_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: LinkLoreMentionInput,
) -> GraphQLResult<LoreEntry> {
    let (source, names) = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let source = entry_by_id(&mut conn, input.source_entry_id)
            .await
            .ok()
            .flatten()
            .ok_or_else(not_found)?;
        let target = entry_by_id(&mut conn, input.target_entry_id)
            .await
            .ok()
            .flatten()
            .filter(|target| target.world_id == source.world_id)
            .ok_or_else(not_found)?;
        require_runs_world(
            &mut conn,
            &Viewer::caller(user_id, is_admin),
            source.world_id,
        )
        .await?;
        refuse_if_paused_pg(&mut conn, source.world_id)
            .await
            .map_err(Error::from)?;
        let names = entry_names(&mut conn, &target).await.map_err(database)?;
        (source, names)
    };
    if source.current_revision_id != input.expected_current_revision_id {
        return Err(Error::new(
            "someone else saved this entry first; reload the mentions and try again",
        ));
    }
    let occurrence =
        usize::try_from(input.occurrence).map_err(|_| Error::new("no such mention"))?;
    let content = link_mention(&source.content, &names, occurrence)
        .ok_or_else(|| Error::new("that mention is no longer in the entry"))?;
    crate::graphql::mutations_lore::update_lore_entry_impl(
        state,
        user_id,
        is_admin,
        crate::graphql::mutations_lore::UpdateLoreEntryInput {
            lore_entry_id: source.id,
            title: None,
            content: Some(content),
            expected_current_revision_id: source.current_revision_id,
        },
    )
    .await
    .map_err(|e| Error::new(e.to_string()))
}

#[derive(Default)]
pub struct LoreWikiQuery;

#[Object]
impl LoreWikiQuery {
    /// A lore entry's title, cover and opening lines, for the preview a
    /// link shows. Null when the caller may not see the entry.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_link_preview(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<Option<LoreLinkPreview>> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        crate::graphql::require_visible_world(
            app_state(ctx)?,
            viewer.user_id,
            viewer.is_admin,
            world_id,
        )
        .await?;
        lore_link_preview_impl(app_state(ctx)?, viewer, world_id, lore_entry_id).await
    }

    /// What the world's lore needs, for whoever runs it: titles links ask
    /// for that nothing has, entries nothing links to or from, drafts left
    /// for 30 days, and titles used twice.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_upkeep(&self, ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<LoreUpkeep> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        lore_upkeep_impl(app_state(ctx)?, viewer, world_id).await
    }

    /// Entries naming this one (by title or alias) without linking to it,
    /// for whoever runs the world.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_unlinked_mentions(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<Vec<LoreMention>> {
        let world_id =
            crate::graphql::queries::lore::world_id_for_lore_entry(ctx, lore_entry_id).await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        lore_unlinked_mentions_impl(app_state(ctx)?, viewer, lore_entry_id).await
    }
}

#[derive(Default)]
pub struct LoreWikiMutation;

#[Object]
impl LoreWikiMutation {
    /// Give an entry another name links may use. Refused when another
    /// entry has it as a title or an alias.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn add_lore_alias(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
        alias: String,
    ) -> GraphQLResult<GraphQLLoreAlias> {
        let auth_user = authenticated_user(ctx)?;
        add_lore_alias_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            lore_entry_id,
            &alias,
        )
        .await
    }

    /// Take an alias off its entry.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn remove_lore_alias(&self, ctx: &Context<'_>, alias_id: Uuid) -> GraphQLResult<bool> {
        let auth_user = authenticated_user(ctx)?;
        remove_lore_alias_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            alias_id,
        )
        .await
    }

    /// Make one unlinked mention a link, as a revision of the entry that
    /// mentions. Returns that entry.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn link_lore_mention(
        &self,
        ctx: &Context<'_>,
        input: LinkLoreMentionInput,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        let auth_user = authenticated_user(ctx)?;
        link_lore_mention_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            input,
        )
        .await
        .map(GraphQLLoreEntry::from)
    }
}

#[cfg(test)]
#[path = "lore_wiki_tests.rs"]
mod tests;
