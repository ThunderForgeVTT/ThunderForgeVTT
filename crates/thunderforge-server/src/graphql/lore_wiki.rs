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
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::lore_permissions::require_lore_permission;
use crate::auth::viewer::Viewer;
use crate::graphql::lore_imagery::LoreImage;
use crate::graphql::lore_reader::SecretSight;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::links::{LinkReader, resolve_title};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;
use crate::play_pause::gate::refuse_if_paused;
use crate::schema::{world_lore_aliases, world_lore_entries, world_lore_links};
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

fn entry_names(conn: &mut PgConnection, entry: &LoreEntry) -> QueryResult<Vec<String>> {
    let mut names = vec![entry.title.clone()];
    names.extend(
        world_lore_aliases::table
            .filter(world_lore_aliases::lore_entry_id.eq(entry.id))
            .select(world_lore_aliases::alias)
            .load::<String>(conn)?,
    );
    Ok(names)
}

/// The aliases of `lore_entry_id`, alphabetical.
pub fn aliases_of(
    conn: &mut PgConnection,
    lore_entry_id: Uuid,
) -> QueryResult<Vec<GraphQLLoreAlias>> {
    world_lore_aliases::table
        .filter(world_lore_aliases::lore_entry_id.eq(lore_entry_id))
        .order(world_lore_aliases::alias.asc())
        .select((world_lore_aliases::id, world_lore_aliases::alias))
        .load::<(Uuid, String)>(conn)
        .map(|rows| {
            rows.into_iter()
                .map(|(id, alias)| GraphQLLoreAlias { id, alias })
                .collect()
        })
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
    let mut conn = state.db_pool.get().map_err(database)?;
    tokio::task::spawn_blocking(move || -> QueryResult<Option<LoreLinkPreview>> {
        let Some(entry) = world_lore_entries::table
            .find(lore_entry_id)
            .filter(world_lore_entries::world_id.eq(world_id))
            .select(LoreEntry::as_select())
            .first::<LoreEntry>(&mut conn)
            .optional()?
        else {
            return Ok(None);
        };
        if !crate::auth::lore_visibility::is_lore_visible_sync(&mut conn, viewer, entry.id)? {
            return Ok(None);
        }
        let sight = SecretSight::for_viewer(&mut conn, &viewer, world_id);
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
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(database)
}

fn require_runs_world(
    conn: &mut PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
) -> GraphQLResult<()> {
    if viewer.runs_world(conn, world_id) {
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
    let mut conn = state.db_pool.get().map_err(database)?;
    tokio::task::spawn_blocking(move || -> GraphQLResult<LoreUpkeep> {
        require_runs_world(&mut conn, &viewer, world_id)?;
        let entries = world_lore_entries::table
            .filter(world_lore_entries::world_id.eq(world_id))
            .order(world_lore_entries::title.asc())
            .select(LoreEntry::as_select())
            .load::<LoreEntry>(&mut conn)
            .map_err(database)?;
        let ids: Vec<Uuid> = entries.iter().map(|e| e.id).collect();
        let by_id: BTreeMap<Uuid, &LoreEntry> = entries.iter().map(|e| (e.id, e)).collect();

        // Links whose source is one of the world's entries.
        let links = world_lore_links::table
            .filter(world_lore_links::source_lore_entry_id.eq_any(&ids))
            .select((
                world_lore_links::source_lore_entry_id,
                world_lore_links::raw_title,
                world_lore_links::target_kind,
                world_lore_links::target_lore_entry_id,
            ))
            .load::<(Option<Uuid>, String, String, Option<Uuid>)>(&mut conn)
            .map_err(database)?;
        let incoming: HashSet<Uuid> = world_lore_links::table
            .filter(world_lore_links::target_lore_entry_id.eq_any(&ids))
            .select(world_lore_links::target_lore_entry_id)
            .load::<Option<Uuid>>(&mut conn)
            .map_err(database)?
            .into_iter()
            .flatten()
            .collect();

        // Wanted: unresolved when saved, and still nothing by that name.
        let game_master = LinkReader::game_master();
        let mut wanted: BTreeMap<String, (String, Vec<Uuid>)> = BTreeMap::new();
        let mut linking_out: HashSet<Uuid> = HashSet::new();
        for (source, title, kind, _) in &links {
            let Some(source) = source else { continue };
            if kind != "unresolved" {
                linking_out.insert(*source);
                continue;
            }
            let key = title.trim().to_lowercase();
            let slot = wanted
                .entry(key)
                .or_insert_with(|| (title.trim().to_string(), Vec::new()));
            if !slot.1.contains(source) {
                slot.1.push(*source);
            }
        }
        let mut wanted_titles = Vec::new();
        for (_, (title, askers)) in wanted {
            if resolve_title(&mut conn, world_id, &title, &game_master)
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
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
}

/// Testable core of `loreUnlinkedMentions`, for whoever runs the world.
pub async fn lore_unlinked_mentions_impl(
    state: &AppState,
    viewer: Viewer,
    lore_entry_id: Uuid,
) -> GraphQLResult<Vec<LoreMention>> {
    let mut conn = state.db_pool.get().map_err(database)?;
    tokio::task::spawn_blocking(move || -> GraphQLResult<Vec<LoreMention>> {
        let target = world_lore_entries::table
            .find(lore_entry_id)
            .select(LoreEntry::as_select())
            .first::<LoreEntry>(&mut conn)
            .optional()
            .map_err(database)?
            .ok_or_else(not_found)?;
        require_runs_world(&mut conn, &viewer, target.world_id)?;
        let names = entry_names(&mut conn, &target).map_err(database)?;
        let others = world_lore_entries::table
            .filter(world_lore_entries::world_id.eq(target.world_id))
            .filter(world_lore_entries::id.ne(target.id))
            .order(world_lore_entries::title.asc())
            .select(LoreEntry::as_select())
            .load::<LoreEntry>(&mut conn)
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
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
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
    let mut conn = state.db_pool.get().map_err(database)?;
    tokio::task::spawn_blocking(move || -> GraphQLResult<GraphQLLoreAlias> {
        conn.transaction(|conn| {
            let world_id = world_lore_entries::table
                .find(lore_entry_id)
                .select(world_lore_entries::world_id)
                .first::<Uuid>(conn)
                .map_err(|_| not_found())?;
            refuse_if_paused(conn, world_id).map_err(Error::from)?;
            let lowered = alias.to_lowercase();
            let titled = world_lore_entries::table
                .filter(world_lore_entries::world_id.eq(world_id))
                .select(world_lore_entries::title)
                .load::<String>(conn)
                .map_err(database)?
                .into_iter()
                .find(|title| title.trim().to_lowercase() == lowered);
            if let Some(title) = titled {
                return Err(Error::new(format!(
                    "\"{title}\" is already an entry's title; an alias may not name another entry"
                )));
            }
            let taken = world_lore_aliases::table
                .inner_join(world_lore_entries::table)
                .filter(world_lore_aliases::world_id.eq(world_id))
                .select((world_lore_aliases::alias, world_lore_entries::title))
                .load::<(String, String)>(conn)
                .map_err(database)?
                .into_iter()
                .find(|(a, _)| a.to_lowercase() == lowered);
            if let Some((_, title)) = taken {
                return Err(Error::new(format!(
                    "\"{alias}\" is already an alias of \"{title}\""
                )));
            }
            let id = Uuid::now_v7();
            diesel::insert_into(world_lore_aliases::table)
                .values((
                    world_lore_aliases::id.eq(id),
                    world_lore_aliases::world_id.eq(world_id),
                    world_lore_aliases::lore_entry_id.eq(lore_entry_id),
                    world_lore_aliases::alias.eq(&alias),
                    world_lore_aliases::created_by.eq(user_id),
                    world_lore_aliases::created_at.eq(Utc::now().naive_utc()),
                ))
                .execute(conn)
                .map_err(database)?;
            Ok(GraphQLLoreAlias {
                id,
                alias: alias.clone(),
            })
        })
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
}

/// Testable core of `removeLoreAlias`.
pub async fn remove_lore_alias_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    alias_id: Uuid,
) -> GraphQLResult<bool> {
    let mut conn = state.db_pool.get().map_err(database)?;
    let owner = {
        let found = tokio::task::spawn_blocking(move || {
            world_lore_aliases::table
                .find(alias_id)
                .select((
                    world_lore_aliases::lore_entry_id,
                    world_lore_aliases::world_id,
                ))
                .first::<(Uuid, Uuid)>(&mut conn)
                .optional()
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(database)?;
        found.ok_or_else(|| Error::new("alias not found"))?
    };
    require_lore_permission(
        state,
        user_id,
        is_admin,
        owner.0,
        ActorPermissionLevel::Editor,
    )
    .await?;
    let mut conn = state.db_pool.get().map_err(database)?;
    tokio::task::spawn_blocking(move || -> GraphQLResult<bool> {
        refuse_if_paused(&mut conn, owner.1).map_err(Error::from)?;
        let gone = diesel::delete(world_lore_aliases::table.find(alias_id))
            .execute(&mut conn)
            .map_err(database)?;
        Ok(gone > 0)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
}

/// Testable core of `linkLoreMention`: the mention becomes a link, saved
/// as a revision of the mentioning entry by whoever runs the world.
pub async fn link_lore_mention_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: LinkLoreMentionInput,
) -> GraphQLResult<LoreEntry> {
    let mut conn = state.db_pool.get().map_err(database)?;
    let (source, names) =
        tokio::task::spawn_blocking(move || -> GraphQLResult<(LoreEntry, Vec<String>)> {
            let source = world_lore_entries::table
                .find(input.source_entry_id)
                .select(LoreEntry::as_select())
                .first::<LoreEntry>(&mut conn)
                .map_err(|_| not_found())?;
            let target = world_lore_entries::table
                .find(input.target_entry_id)
                .filter(world_lore_entries::world_id.eq(source.world_id))
                .select(LoreEntry::as_select())
                .first::<LoreEntry>(&mut conn)
                .map_err(|_| not_found())?;
            require_runs_world(
                &mut conn,
                &Viewer::caller(user_id, is_admin),
                source.world_id,
            )?;
            refuse_if_paused(&mut conn, source.world_id).map_err(Error::from)?;
            let names = entry_names(&mut conn, &target).map_err(database)?;
            Ok((source, names))
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))??;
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
