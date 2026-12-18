//! Spec 012: world lore wiki queries — `worldLoreEntries`, `loreEntry`,
//! `loreLinkTargets` (US2's `[[`-autocomplete), `loreEntryRevisions`
//! (US5). See `specs/012-lore-wiki/contracts/lore-crud.md`,
//! `lore-revisions.md`.

use async_graphql::{Context, Enum, Error, Result as GraphQLResult, SimpleObject};
use uuid::Uuid;

use crate::auth::lore_visibility::{is_lore_visible_pg, retain_visible_lore};
use crate::auth::viewer::{Viewer, viewer_for};

use crate::auth::lore_permissions::require_lore_permission;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry, GraphQLLoreRevision};
use crate::graphql::{app_state, authenticated_user, require_visible_world};
use crate::markdown::links::LinkTarget;
use crate::models::{LoreEntry, LoreRevision};
use crate::state::AppState;

/// Where the links in a text were resolved, for [`render_lore_content`].
#[derive(Clone, Copy, Debug)]
pub enum LinksFrom {
    /// The text's own stored links, as its last save resolved them.
    Stored(crate::markdown::links::LinkSource),
    /// Resolved now in the Game Master's view: text only the Game Master
    /// writes and nothing stores links for (the players' recap).
    GameMaster,
}

/// A pooled connection, or the message every lore read gives when none
/// comes.
async fn connection(state: &AppState) -> GraphQLResult<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))
}

/// Renders a world's Markdown for the reader asking (spec 105, FR-023a to
/// FR-025): links resolved as their writer saw them, shown only where this
/// reader may see the target, and marked as leading nowhere only when
/// `show_broken` (the reader may edit the text).
pub async fn render_lore_content(
    ctx: &Context<'_>,
    world_id: Uuid,
    content: &str,
    links: LinksFrom,
    show_broken: bool,
) -> GraphQLResult<String> {
    use crate::markdown::links::{LinkReader, Written, render_links_pg, stored_links_pg};
    let state = app_state(ctx)?;
    let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
    let mut conn = connection(state).await?;
    let failed = |_| Error::new("Failed to resolve lore links");
    let reader = LinkReader::for_viewer_pg(&mut conn, viewer, world_id)
        .await
        .map_err(failed)?;
    let game_master = LinkReader::game_master();
    let stored;
    let written = match links {
        LinksFrom::Stored(source) => {
            stored = stored_links_pg(&mut conn, source).await.map_err(failed)?;
            Written::Stored(&stored)
        }
        LinksFrom::GameMaster => Written::By(&game_master),
    };
    let show_broken = show_broken || reader.runs_world();
    render_links_pg(&mut conn, world_id, content, written, &reader, show_broken)
        .await
        .map_err(failed)
}

/// The world a lore entry belongs to — used by
/// `GraphQLLoreRevision::rendered_html` to resolve links against the
/// right world's entries/actors.
pub async fn world_id_for_lore_entry(
    ctx: &Context<'_>,
    lore_entry_id: Uuid,
) -> GraphQLResult<Uuid> {
    let state = app_state(ctx)?;
    let mut conn = connection(state).await?;
    sqlx::query_scalar!(
        "SELECT world_id FROM world_lore_entries WHERE id = $1",
        lore_entry_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Lore entry not found"))
}

/// The lore entries with these ids, as rows (spec 109: the one place the
/// lore reads spell out `LoreEntry`'s columns for a list by id).
pub(crate) async fn lore_entries_by_ids(
    conn: &mut sqlx::PgConnection,
    ids: &[Uuid],
) -> Result<Vec<LoreEntry>, sqlx::Error> {
    sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries WHERE id = ANY($1)",
        ids
    )
    .fetch_all(&mut *conn)
    .await
}

/// Every lore entry of `world_id`, as rows.
pub(crate) async fn lore_entries_of_world(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<Vec<LoreEntry>, sqlx::Error> {
    sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries WHERE world_id = $1",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// The lore entries whose text links to `target`, once per stored link,
/// that this viewer may see the link of.
///
/// Spec 108 (R4): a link inside a secret, or a Game-Master-only fact, the
/// reader may not see does not make its entry a source.
async fn linking_sources(
    conn: &mut sqlx::PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
    target: LinkTarget,
) -> Result<Vec<LoreEntry>, sqlx::Error> {
    let (lore, actor, item, ability) = match target {
        LinkTarget::LoreEntry(id) => (Some(id), None, None, None),
        LinkTarget::Actor(id) => (None, Some(id), None, None),
        LinkTarget::Item(id) => (None, None, Some(id), None),
        LinkTarget::Ability(id) => (None, None, None, Some(id)),
        _ => return Ok(Vec::new()),
    };
    // Every target column but the one asked for is bound NULL, and
    // `= NULL` is never true.
    let links = sqlx::query!(
        r#"SELECT l.source_lore_entry_id AS "source!", l.secret_key
           FROM world_lore_links l
           INNER JOIN world_lore_entries e ON e.id = l.source_lore_entry_id
           WHERE l.target_lore_entry_id = $1 OR l.target_actor_id = $2
              OR l.target_item_id = $3 OR l.target_ability_id = $4"#,
        lore,
        actor,
        item,
        ability,
    )
    .fetch_all(&mut *conn)
    .await?;
    let sight =
        crate::graphql::lore_reader::SecretSight::for_viewer_pg(conn, viewer, world_id).await;
    let seen: Vec<Uuid> = links
        .into_iter()
        .filter(|link| sight.sees_link(Some(link.source), link.secret_key.as_deref()))
        .map(|link| link.source)
        .collect();
    let entries: std::collections::HashMap<Uuid, LoreEntry> = lore_entries_by_ids(conn, &seen)
        .await?
        .into_iter()
        .map(|entry| (entry.id, entry))
        .collect();
    // One row per link, as the join gave: an entry linking twice is listed
    // twice.
    Ok(seen
        .into_iter()
        .filter_map(|id| entries.get(&id).cloned())
        .collect())
}

/// The lore linking to `target` that this viewer may see, as the
/// "linked from" lists give it.
async fn lore_entries_linking(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    target: LinkTarget,
) -> GraphQLResult<Vec<GraphQLLoreEntry>> {
    let mut conn = connection(state).await?;
    let rows = linking_sources(&mut conn, &viewer, world_id, target)
        .await
        .map_err(|_| Error::new("Failed to load linked-from entries"))?;
    drop(conn);

    // Spec 015: a disabled source entry must not leak its title/content
    // through a target's "linked from" list.
    let rows = crate::moderation::filter_visible(state, "world_lore_entry", rows, |e| e.id).await?;
    // Spec 105 (R4): a hidden source must not leak its title through a
    // target's "linked from" list.
    let rows = retain_visible_lore(state, viewer, world_id, rows).await?;
    Ok(rows.into_iter().map(GraphQLLoreEntry::from).collect())
}

/// Every lore entry whose body currently contains a resolved in-text
/// link to `target_lore_entry_id` (FR-006).
pub async fn lore_entries_linking_to(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    target_lore_entry_id: Uuid,
) -> GraphQLResult<Vec<GraphQLLoreEntry>> {
    lore_entries_linking(
        state,
        viewer,
        world_id,
        LinkTarget::LoreEntry(target_lore_entry_id),
    )
    .await
}

/// Every lore entry whose body currently contains a resolved in-text
/// link to `target_actor_id` — the actor-side counterpart of
/// `lore_entries_linking_to`, called from `queries::actor`.
pub async fn lore_entries_linking_to_actor(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    target_actor_id: Uuid,
) -> GraphQLResult<Vec<GraphQLLoreEntry>> {
    lore_entries_linking(state, viewer, world_id, LinkTarget::Actor(target_actor_id)).await
}

/// Every lore entry whose body currently contains a resolved in-text
/// link to `target_item_id` — spec 013 (US3)'s item-side counterpart of
/// `lore_entries_linking_to`/`lore_entries_linking_to_actor`, called from
/// `GraphQLItem::linked_from_lore`.
pub async fn lore_entries_linking_to_item(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    target_item_id: Uuid,
) -> GraphQLResult<Vec<GraphQLLoreEntry>> {
    lore_entries_linking(state, viewer, world_id, LinkTarget::Item(target_item_id)).await
}

/// Spec 025 (FR-029): every lore entry whose body currently contains a
/// resolved in-text link to this ability, with the same moderation filter
/// as `lore_entries_linking_to_item` — a DMCA-disabled source entry must
/// not leak its title through a backlink list.
///
/// Reachable only through `GraphQLAbility`, whose own query already denies a
/// non-DM access to a GM-only ability, so no extra visibility filter is needed
/// here.
pub async fn lore_entries_linking_to_ability(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    target_ability_id: Uuid,
) -> GraphQLResult<Vec<GraphQLLoreEntry>> {
    lore_entries_linking(
        state,
        viewer,
        world_id,
        LinkTarget::Ability(target_ability_id),
    )
    .await
}

/// Testable core of `LoreQuery::world_lore_entries`. Listing is not
/// permission-gated beyond world membership — `myPermissionLevel` on
/// each entry tells the client what UI to show (contracts/lore-crud.md).
pub async fn world_lore_entries_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<Vec<LoreEntry>> {
    world_lore_entries_for(state, Viewer::caller(user_id, is_admin), world_id).await
}

/// [`world_lore_entries_impl`] for a [`Viewer`], who may be reading as a
/// player (spec 105 view-as, spec 107 R6).
pub async fn world_lore_entries_for(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
) -> GraphQLResult<Vec<LoreEntry>> {
    require_visible_world(state, viewer.user_id, viewer.is_admin, world_id).await?;

    let mut conn = connection(state).await?;
    let rows = lore_entries_of_world(&mut conn, world_id)
        .await
        .map_err(|_| Error::new("Failed to load world lore entries"))?;
    drop(conn);

    // Spec 015: excluded from list queries entirely when disabled.
    let rows = crate::moderation::filter_visible(state, "world_lore_entry", rows, |e| e.id).await?;
    // Spec 105 (R4): a hidden entry is listed only for those who may see it.
    retain_visible_lore(state, viewer, world_id, rows).await
}

/// Testable core of `LoreQuery::lore_entry`. Returns `None` (not an
/// error) for a stale/nonexistent slug (FR-014); denies non-members
/// entirely (FR-015).
pub async fn lore_entry_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    slug: &str,
) -> GraphQLResult<Option<(LoreEntry, Option<Uuid>)>> {
    lore_entry_for(state, Viewer::caller(user_id, is_admin), world_id, slug).await
}

/// The entry of `world_id` with this id, or (with no id) this slug.
async fn lore_entry_addressed(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    by_id: Option<Uuid>,
    slug: &str,
) -> Result<Option<LoreEntry>, sqlx::Error> {
    match by_id {
        Some(id) => {
            sqlx::query_as!(
                LoreEntry,
                "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                        created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                        cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                        date_start_year, date_start_month, date_start_day, date_end_year,
                        date_end_month, date_end_day
                 FROM world_lore_entries WHERE world_id = $1 AND id = $2
                 LIMIT 1",
                world_id,
                id
            )
            .fetch_optional(&mut *conn)
            .await
        }
        None => {
            sqlx::query_as!(
                LoreEntry,
                "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                        created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                        cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                        date_start_year, date_start_month, date_start_day, date_end_year,
                        date_end_month, date_end_day
                 FROM world_lore_entries WHERE world_id = $1 AND slug = $2
                 LIMIT 1",
                world_id,
                slug
            )
            .fetch_optional(&mut *conn)
            .await
        }
    }
}

/// [`lore_entry_impl`] for a [`Viewer`].
pub async fn lore_entry_for(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    slug: &str,
) -> GraphQLResult<Option<(LoreEntry, Option<Uuid>)>> {
    let (user_id, is_admin) = (viewer.user_id, viewer.is_admin);
    require_visible_world(state, user_id, is_admin, world_id).await?;

    let mut conn = connection(state).await?;

    // Spec 105 (R9, FR-011): an entry is addressed by its id. A slug, from
    // a link written before, still finds it.
    let by_id = Uuid::parse_str(slug).ok();
    let failed = |_| Error::new("Failed to load lore entry");
    let row = lore_entry_addressed(&mut conn, world_id, by_id, slug)
        .await
        .map_err(failed)?;
    // Spec 105 (R4): a hidden entry is missing to whoever may not see it.
    let row = match row {
        Some(row)
            if is_lore_visible_pg(&mut conn, viewer, row.id)
                .await
                .map_err(failed)? =>
        {
            Some(row)
        }
        _ => None,
    };
    drop(conn);

    // Spec 015: a single-entity query returns a moderation placeholder
    // instead of real content, for every caller including the owner
    // (contracts/graphql-moderation.md) — never excluded like a list.
    let Some(row) = row else {
        return Ok(None);
    };
    if crate::moderation::effective_status(state, "world_lore_entry", row.id)
        .await?
        .is_some()
    {
        let now = chrono::Utc::now().naive_utc();
        let case_id = crate::moderation::active_case_id(state, "world_lore_entry", row.id).await?;
        return Ok(Some((
            crate::models::LoreEntry {
                id: row.id,
                world_id: row.world_id,
                title: "[Content removed in response to a takedown notice]".to_string(),
                slug: row.slug,
                content: String::new(),
                current_revision_id: None,
                created_by: row.created_by,
                created_at: now,
                updated_at: now,
                // Spec 031 (FR-038): a placeholder sits nowhere, for the same
                // reason it carries no tags — where a disabled entry lived in
                // the tree is a fact about the removed content, and the point
                // of the placeholder is that none of that is disclosed.
                parent_id: None,
                hidden: row.hidden,
                // A placeholder shows none of the removed entry's images.
                cover_asset_id: None,
                cover_focal_x: 0.5,
                cover_focal_y: 0.5,
                lead_asset_id: None,
                lead_caption: None,
                drop_cap: false,
                kind: None,
                field_values: serde_json::json!({}),
                date_start_year: None,
                date_start_month: None,
                date_start_day: None,
                date_end_year: None,
                date_end_month: None,
                date_end_day: None,
            },
            case_id,
        )));
    }
    Ok(Some((row, None)))
}

#[derive(Enum, Debug, Copy, Clone, Eq, PartialEq)]
pub enum GraphQLLoreLinkTargetKind {
    LoreEntry,
    Actor,
    Item,
    Ability,
    /// Spec 105 (T064).
    Scene,
    /// Spec 106 (US7): offered only once shown to the author.
    Objective,
}

/// One autocomplete candidate for the editor's `[[`-trigger popover
/// (T034, FR-007a).
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLLoreLinkTarget {
    pub id: Uuid,
    pub title: String,
    pub kind: GraphQLLoreLinkTargetKind,
}

/// Testable core of `LoreQuery::lore_link_targets`. Returns lore entries
/// and actors whose title/label starts with `prefix` (case-insensitive),
/// distinct and disambiguated by `kind` (FR-007a) so an author picks the
/// intended target explicitly rather than typing an ambiguous title.
pub async fn lore_link_targets_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    prefix: &str,
) -> GraphQLResult<Vec<GraphQLLoreLinkTarget>> {
    require_visible_world(state, user_id, is_admin, world_id).await?;

    // FR-024b: computed first, so the ability branch below can hide GM-only
    // names from a non-DM author.
    let caller_is_dm =
        crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await?;

    let mut conn = connection(state).await?;
    let pattern = format!("{}%", prefix.replace('%', "\\%").replace('_', "\\_"));
    link_targets(
        &mut conn,
        user_id,
        is_admin,
        world_id,
        caller_is_dm,
        &pattern,
    )
    .await
    .map_err(|_| Error::new("Failed to search lore link targets"))
}

/// The autocomplete candidates whose names match `pattern` (an ILIKE
/// pattern), in kind order.
async fn link_targets(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    caller_is_dm: bool,
    pattern: &str,
) -> Result<Vec<GraphQLLoreLinkTarget>, sqlx::Error> {
    let mut results = Vec::new();
    let candidate = |kind| move |(id, title)| GraphQLLoreLinkTarget { id, title, kind };

    // Spec 105 (R8): an author is offered only what they may see, so the
    // popover cannot be used to probe for a hidden entry's name.
    let lore_matches: Vec<(Uuid, String, bool)> = sqlx::query!(
        "SELECT id, title, hidden FROM world_lore_entries
         WHERE world_id = $1 AND title ILIKE $2",
        world_id,
        pattern,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.id, row.title, row.hidden))
    .collect();
    let lore_matches = crate::auth::lore_visibility::retain_visible_pg(
        conn,
        Viewer::caller(user_id, is_admin),
        world_id,
        lore_matches,
        |(id, _, hidden)| crate::auth::lore_visibility::LoreVisibility {
            id: *id,
            hidden: *hidden,
        },
    )
    .await?;
    results.extend(
        lore_matches
            .into_iter()
            .map(|(id, title, _)| (id, title))
            .map(candidate(GraphQLLoreLinkTargetKind::LoreEntry)),
    );

    // A hidden NPC is not a name a player can be offered (owner decision
    // 2026-09-15), for the reason GM-only abilities are withheld below;
    // one shown to them (spec 105) is.
    let actor_matches: Vec<(Uuid, String, bool, bool, Uuid)> = sqlx::query!(
        "SELECT id, label, is_npc, visible_to_players, owned_by FROM world_actors
         WHERE world_id = $1 AND label ILIKE $2",
        world_id,
        pattern,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| {
        (
            row.id,
            row.label,
            row.is_npc,
            row.visible_to_players,
            row.owned_by,
        )
    })
    .collect();
    let actor_matches = crate::auth::npc_visibility::retain_visible_sync_pg(
        conn,
        Viewer::caller(user_id, is_admin),
        world_id,
        actor_matches,
        |(id, _, is_npc, visible_to_players, owned_by)| crate::auth::npc_visibility::Visibility {
            id: *id,
            is_npc: *is_npc,
            visible_to_players: *visible_to_players,
            owned_by: *owned_by,
        },
    )
    .await?;
    results.extend(
        actor_matches
            .into_iter()
            .map(|(id, label, ..)| (id, label))
            .map(candidate(GraphQLLoreLinkTargetKind::Actor)),
    );

    // Spec 013 (US3): items are a third valid link target, alongside
    // lore entries and actors. Item names may collide (FR-019 of spec
    // 013), so — unlike lore-entry/actor titles, which this query
    // already treats as independently listable matches — every
    // matching item is still surfaced here as its own candidate; the
    // author picks the intended one explicitly (FR-016).
    results.extend(
        sqlx::query!(
            "SELECT id, name FROM world_items WHERE world_id = $1 AND name ILIKE $2",
            world_id,
            pattern,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|row| (row.id, row.name))
        .map(candidate(GraphQLLoreLinkTargetKind::Item)),
    );

    // Spec 025 (FR-024b/FR-030b): a non-DM author must not discover
    // GM-only ability names through the `[[` popover.
    results.extend(
        sqlx::query!(
            "SELECT id, name FROM world_abilities
             WHERE world_id = $1 AND name ILIKE $2 AND ($3 OR gm_only = false)",
            world_id,
            pattern,
            caller_is_dm,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|row| (row.id, row.name))
        .map(candidate(GraphQLLoreLinkTargetKind::Ability)),
    );

    // Spec 105 (T064): scenes too; one hidden from players is offered
    // only to those who run the world.
    results.extend(
        sqlx::query!(
            "SELECT scene_id, name FROM scenes
             WHERE world_id = $1 AND name ILIKE $2 AND ($3 OR hidden = false)",
            world_id,
            pattern,
            caller_is_dm,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|row| (row.scene_id, row.name))
        .map(candidate(GraphQLLoreLinkTargetKind::Scene)),
    );

    // Spec 106 (US7): objectives, each hidden until shown, so a player
    // is offered only those shown to them.
    let reader = crate::markdown::links::LinkReader::for_viewer_pg(
        conn,
        Viewer::caller(user_id, is_admin),
        world_id,
    )
    .await?;
    results.extend(
        sqlx::query!(
            "SELECT id, title FROM world_objectives WHERE world_id = $1 AND title ILIKE $2",
            world_id,
            pattern,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .filter(|row| reader.sees_objective(row.id))
        .map(|row| (row.id, row.title))
        .map(candidate(GraphQLLoreLinkTargetKind::Objective)),
    );

    Ok(results)
}

/// Testable core of `LoreQuery::lore_entry_revisions`. Viewer-or-above
/// check (FR-017); newest-first ordering.
///
/// `require_lore_permission`'s `Viewer` minimum alone is not a real gate
/// (every caller — member or not — defaults to `Viewer` when no explicit
/// row exists), so world membership is checked explicitly first, the
/// same way `world_lore_entries_impl`/`lore_entry_impl` do (FR-015).
pub async fn lore_entry_revisions_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    lore_entry_id: Uuid,
) -> GraphQLResult<Vec<LoreRevision>> {
    let world_id = {
        let mut conn = connection(state).await?;
        sqlx::query_scalar!(
            "SELECT world_id FROM world_lore_entries WHERE id = $1",
            lore_entry_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(|_| Error::new("Failed to load lore entry"))?
        .ok_or_else(|| Error::new("Lore entry not found"))?
    };
    require_visible_world(state, user_id, is_admin, world_id).await?;
    // Spec 105 (R4): a hidden entry's history is as missing as the entry.
    crate::auth::lore_visibility::require_lore_visible(
        state,
        Viewer::caller(user_id, is_admin),
        lore_entry_id,
    )
    .await?;
    require_lore_permission(
        state,
        user_id,
        is_admin,
        lore_entry_id,
        ActorPermissionLevel::Viewer,
    )
    .await?;

    let mut conn = connection(state).await?;
    sqlx::query_as!(
        LoreRevision,
        "SELECT id, lore_entry_id, content_markdown, author_id, restored_from_revision_id,
                created_at
         FROM world_lore_revisions
         WHERE lore_entry_id = $1
         ORDER BY created_at DESC",
        lore_entry_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load lore entry revisions"))
}

use crate::mcp::directive::mcp;

#[derive(Default)]
pub struct LoreQuery;

#[async_graphql::Object]
impl LoreQuery {
    /// Every lore entry in the world, visible to any member (FR-001), each
    /// with its whole text. To find your way around a large world, page
    /// through `loreEntryIndex` or `searchLoreEntries` instead.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_lore_entries(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLLoreEntry>> {
        let state = app_state(ctx)?;
        let viewer = viewer_for(ctx, world_id).await?;
        let entries = world_lore_entries_for(state, viewer, world_id).await?;
        Ok(entries.into_iter().map(GraphQLLoreEntry::from).collect())
    }

    /// The canonical detail-page lookup by `(worldId, slug)` — `null` for
    /// a stale/nonexistent slug (FR-014). With an id from another tool, use
    /// `loreEntryById`.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_entry(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        slug: String,
    ) -> GraphQLResult<Option<GraphQLLoreEntry>> {
        let state = app_state(ctx)?;
        let viewer = viewer_for(ctx, world_id).await?;
        let entry = lore_entry_for(state, viewer, world_id, &slug).await?;
        Ok(entry.map(|(row, moderation_case_id)| GraphQLLoreEntry {
            moderated: moderation_case_id.is_some(),
            moderation_case_id,
            ..GraphQLLoreEntry::from(row)
        }))
    }

    /// Spec 105 (FR-008): the lore whose title or body contains `query`, as
    /// the viewer may see it, recently changed first, at most 50. Not a
    /// tool since spec 117: assistants use `searchLoreEntries`.
    async fn search_lore(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        query: String,
    ) -> GraphQLResult<Vec<crate::graphql::lore_destination::GraphQLLoreSearchHit>> {
        let state = app_state(ctx)?;
        let viewer = viewer_for(ctx, world_id).await?;
        let hits =
            crate::graphql::lore_destination::search_lore_impl(state, viewer, world_id, &query)
                .await?;
        Ok(hits
            .into_iter()
            .map(
                |(entry, excerpt)| crate::graphql::lore_destination::GraphQLLoreSearchHit {
                    entry: GraphQLLoreEntry::from(entry),
                    excerpt,
                },
            )
            .collect())
    }

    /// Autocomplete candidates for the editor's `[[`-trigger popover
    /// (FR-007a).
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_link_targets(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        prefix: String,
    ) -> GraphQLResult<Vec<GraphQLLoreLinkTarget>> {
        let state = app_state(ctx)?;
        let viewer = viewer_for(ctx, world_id).await?;
        lore_link_targets_impl(state, viewer.user_id, viewer.is_admin, world_id, &prefix).await
    }

    /// Full revision history for a lore entry, newest first (FR-017). To
    /// see what changed between two of them, use `loreRevisionDiff`.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_entry_revisions(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLLoreRevision>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let revisions =
            lore_entry_revisions_impl(state, auth_user.user_id, auth_user.is_admin, lore_entry_id)
                .await?;
        Ok(revisions
            .into_iter()
            .map(GraphQLLoreRevision::from)
            .collect())
    }
}

#[cfg(test)]
#[path = "lore_tests.rs"]
mod tests;
