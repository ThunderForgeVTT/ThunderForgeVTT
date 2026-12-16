//! Spec 012: world lore wiki queries — `worldLoreEntries`, `loreEntry`,
//! `loreLinkTargets` (US2's `[[`-autocomplete), `loreEntryRevisions`
//! (US5). See `specs/012-lore-wiki/contracts/lore-crud.md`,
//! `lore-revisions.md`.

use async_graphql::{Context, Enum, Error, Result as GraphQLResult, SimpleObject};
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::lore_visibility::{is_lore_visible_sync, retain_visible_lore};
use crate::auth::viewer::{Viewer, viewer_for};

use crate::auth::lore_permissions::require_lore_permission;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry, GraphQLLoreRevision};
use crate::graphql::{app_state, authenticated_user, require_visible_world};
use crate::models::{LoreEntry, LoreRevision};
use crate::schema::{
    world_abilities, world_actors, world_items, world_lore_entries, world_lore_links,
    world_lore_revisions,
};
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
    let state = app_state(ctx)?;
    let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let content = content.to_string();
    tokio::task::spawn_blocking(move || {
        use crate::markdown::links::{LinkReader, Written, render_links, stored_links};
        let reader = LinkReader::for_viewer(&mut conn, viewer, world_id)?;
        let game_master = LinkReader::game_master();
        let stored;
        let written = match links {
            LinksFrom::Stored(source) => {
                stored = stored_links(&mut conn, source)?;
                Written::Stored(&stored)
            }
            LinksFrom::GameMaster => Written::By(&game_master),
        };
        let show_broken = show_broken || reader.runs_world();
        render_links(&mut conn, world_id, &content, written, &reader, show_broken)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|_| Error::new("Failed to resolve lore links"))
}

/// The world a lore entry belongs to — used by
/// `GraphQLLoreRevision::rendered_html` to resolve links against the
/// right world's entries/actors.
pub async fn world_id_for_lore_entry(
    ctx: &Context<'_>,
    lore_entry_id: Uuid,
) -> GraphQLResult<Uuid> {
    let state = app_state(ctx)?;
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    tokio::task::spawn_blocking(move || {
        world_lore_entries::table
            .filter(world_lore_entries::id.eq(lore_entry_id))
            .select(world_lore_entries::world_id)
            .first::<Uuid>(&mut conn)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|_| Error::new("Lore entry not found"))
}

/// Spec 108 (R4): a link inside a secret, or a Game-Master-only fact,
/// the reader may not see does not make its entry a source.
fn seen_sources(
    conn: &mut PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
    rows: Vec<(LoreEntry, Option<String>)>,
) -> Vec<LoreEntry> {
    let sight = crate::graphql::lore_reader::SecretSight::for_viewer(conn, viewer, world_id);
    rows.into_iter()
        .filter(|(entry, key)| sight.sees_link(Some(entry.id), key.as_deref()))
        .map(|(entry, _)| entry)
        .collect()
}

/// Every lore entry whose body currently contains a resolved in-text
/// link to `target_lore_entry_id` (FR-006).
pub async fn lore_entries_linking_to(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    target_lore_entry_id: Uuid,
) -> GraphQLResult<Vec<GraphQLLoreEntry>> {
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let rows =
        tokio::task::spawn_blocking(move || {
            world_lore_links::table
                .filter(world_lore_links::target_lore_entry_id.eq(target_lore_entry_id))
                .inner_join(world_lore_entries::table.on(
                    world_lore_links::source_lore_entry_id.eq(world_lore_entries::id.nullable()),
                ))
                .select((LoreEntry::as_select(), world_lore_links::secret_key))
                .load::<(LoreEntry, Option<String>)>(&mut conn)
                .map(|rows| seen_sources(&mut conn, &viewer, world_id, rows))
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(|_| Error::new("Failed to load linked-from entries"))?;

    // Spec 015: a disabled source entry must not leak its title/content
    // through a target's "linked from" list.
    let rows = crate::moderation::filter_visible(state, "world_lore_entry", rows, |e| e.id).await?;
    // Spec 105 (R4): a hidden source must not leak its title through a
    // target's "linked from" list.
    let rows = retain_visible_lore(state, viewer, world_id, rows).await?;
    Ok(rows.into_iter().map(GraphQLLoreEntry::from).collect())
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
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let rows =
        tokio::task::spawn_blocking(move || {
            world_lore_links::table
                .filter(world_lore_links::target_actor_id.eq(target_actor_id))
                .inner_join(world_lore_entries::table.on(
                    world_lore_links::source_lore_entry_id.eq(world_lore_entries::id.nullable()),
                ))
                .select((LoreEntry::as_select(), world_lore_links::secret_key))
                .load::<(LoreEntry, Option<String>)>(&mut conn)
                .map(|rows| seen_sources(&mut conn, &viewer, world_id, rows))
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(|_| Error::new("Failed to load linked-from entries"))?;

    let rows = crate::moderation::filter_visible(state, "world_lore_entry", rows, |e| e.id).await?;
    // Spec 105 (R4): a hidden source must not leak its title through a
    // target's "linked from" list.
    let rows = retain_visible_lore(state, viewer, world_id, rows).await?;
    Ok(rows.into_iter().map(GraphQLLoreEntry::from).collect())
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
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let rows =
        tokio::task::spawn_blocking(move || {
            world_lore_links::table
                .filter(world_lore_links::target_item_id.eq(target_item_id))
                .inner_join(world_lore_entries::table.on(
                    world_lore_links::source_lore_entry_id.eq(world_lore_entries::id.nullable()),
                ))
                .select((LoreEntry::as_select(), world_lore_links::secret_key))
                .load::<(LoreEntry, Option<String>)>(&mut conn)
                .map(|rows| seen_sources(&mut conn, &viewer, world_id, rows))
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(|_| Error::new("Failed to load linked-from entries"))?;

    let rows = crate::moderation::filter_visible(state, "world_lore_entry", rows, |e| e.id).await?;
    // Spec 105 (R4): a hidden source must not leak its title through a
    // target's "linked from" list.
    let rows = retain_visible_lore(state, viewer, world_id, rows).await?;
    Ok(rows.into_iter().map(GraphQLLoreEntry::from).collect())
}

/// Spec 025 (FR-029): every lore entry whose body currently contains a
/// resolved in-text link to this ability. Verbatim copy of
/// `lore_entries_linking_to_item`, including its moderation filter — a
/// DMCA-disabled source entry must not leak its title through a backlink list.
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
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let rows =
        tokio::task::spawn_blocking(move || {
            world_lore_links::table
                .filter(world_lore_links::target_ability_id.eq(target_ability_id))
                .inner_join(world_lore_entries::table.on(
                    world_lore_links::source_lore_entry_id.eq(world_lore_entries::id.nullable()),
                ))
                .select((LoreEntry::as_select(), world_lore_links::secret_key))
                .load::<(LoreEntry, Option<String>)>(&mut conn)
                .map(|rows| seen_sources(&mut conn, &viewer, world_id, rows))
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(|_| Error::new("Failed to load linked-from entries"))?;

    let rows = crate::moderation::filter_visible(state, "world_lore_entry", rows, |e| e.id).await?;
    // Spec 105 (R4): a hidden source must not leak its title through a
    // target's "linked from" list.
    let rows = retain_visible_lore(state, viewer, world_id, rows).await?;
    Ok(rows.into_iter().map(GraphQLLoreEntry::from).collect())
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

    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let rows = tokio::task::spawn_blocking(move || {
        world_lore_entries::table
            .filter(world_lore_entries::world_id.eq(world_id))
            .select(LoreEntry::as_select())
            .load::<LoreEntry>(&mut conn)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|_| Error::new("Failed to load world lore entries"))?;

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

/// [`lore_entry_impl`] for a [`Viewer`].
pub async fn lore_entry_for(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    slug: &str,
) -> GraphQLResult<Option<(LoreEntry, Option<Uuid>)>> {
    let (user_id, is_admin) = (viewer.user_id, viewer.is_admin);
    require_visible_world(state, user_id, is_admin, world_id).await?;

    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // Spec 105 (R9, FR-011): an entry is addressed by its id. A slug, from
    // a link written before, still finds it.
    let by_id = Uuid::parse_str(slug).ok();
    let slug = slug.to_string();
    let row = tokio::task::spawn_blocking(move || {
        let query = world_lore_entries::table
            .filter(world_lore_entries::world_id.eq(world_id))
            .select(LoreEntry::as_select())
            .into_boxed();
        let query = match by_id {
            Some(id) => query.filter(world_lore_entries::id.eq(id)),
            None => query.filter(world_lore_entries::slug.eq(slug)),
        };
        let row = query.first::<LoreEntry>(&mut conn).optional()?;
        // Spec 105 (R4): a hidden entry is missing to whoever may not see it.
        match row {
            Some(row) if is_lore_visible_sync(&mut conn, viewer, row.id)? => Ok(Some(row)),
            _ => Ok::<_, diesel::result::Error>(None),
        }
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|_| Error::new("Failed to load lore entry"))?;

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

    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // FR-024b: computed here, outside the blocking closure, so the ability
    // branch below can hide GM-only names from a non-DM author.
    let caller_is_dm =
        crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await?;

    let pattern = format!("{}%", prefix.replace('%', "\\%").replace('_', "\\_"));

    tokio::task::spawn_blocking(move || {
        let mut results = Vec::new();

        // Spec 105 (R8): an author is offered only what they may see, so the
        // popover cannot be used to probe for a hidden entry's name.
        let lore_matches = world_lore_entries::table
            .filter(world_lore_entries::world_id.eq(world_id))
            .filter(world_lore_entries::title.ilike(&pattern))
            .select((
                world_lore_entries::id,
                world_lore_entries::title,
                world_lore_entries::hidden,
            ))
            .load::<(Uuid, String, bool)>(&mut conn)?;
        let lore_matches = crate::auth::lore_visibility::retain_visible_sync(
            &mut conn,
            Viewer::caller(user_id, is_admin),
            world_id,
            lore_matches,
            |(id, _, hidden)| crate::auth::lore_visibility::LoreVisibility {
                id: *id,
                hidden: *hidden,
            },
        )?;
        let lore_matches = lore_matches.into_iter().map(|(id, title, _)| (id, title));
        results.extend(
            lore_matches
                .into_iter()
                .map(|(id, title)| GraphQLLoreLinkTarget {
                    id,
                    title,
                    kind: GraphQLLoreLinkTargetKind::LoreEntry,
                }),
        );

        // A hidden NPC is not a name a player can be offered (owner decision
        // 2026-09-15), for the reason GM-only abilities are withheld below;
        // one shown to them (spec 105) is.
        let actor_matches = world_actors::table
            .filter(world_actors::world_id.eq(world_id))
            .filter(world_actors::label.ilike(&pattern))
            .select((
                world_actors::id,
                world_actors::label,
                world_actors::is_npc,
                world_actors::visible_to_players,
                world_actors::owned_by,
            ))
            .load::<(Uuid, String, bool, bool, Uuid)>(&mut conn)?;
        let actor_matches = crate::auth::npc_visibility::retain_visible_sync(
            &mut conn,
            Viewer::caller(user_id, is_admin),
            world_id,
            actor_matches,
            |(id, _, is_npc, visible_to_players, owned_by)| {
                crate::auth::npc_visibility::Visibility {
                    id: *id,
                    is_npc: *is_npc,
                    visible_to_players: *visible_to_players,
                    owned_by: *owned_by,
                }
            },
        )?;
        let actor_matches = actor_matches.into_iter().map(|(id, label, ..)| (id, label));
        results.extend(
            actor_matches
                .into_iter()
                .map(|(id, title)| GraphQLLoreLinkTarget {
                    id,
                    title,
                    kind: GraphQLLoreLinkTargetKind::Actor,
                }),
        );

        // Spec 013 (US3): items are a third valid link target, alongside
        // lore entries and actors. Item names may collide (FR-019 of spec
        // 013), so — unlike lore-entry/actor titles, which this query
        // already treats as independently listable matches — every
        // matching item is still surfaced here as its own candidate; the
        // author picks the intended one explicitly (FR-016).
        let item_matches = world_items::table
            .filter(world_items::world_id.eq(world_id))
            .filter(world_items::name.ilike(&pattern))
            .select((world_items::id, world_items::name))
            .load::<(Uuid, String)>(&mut conn)?;
        results.extend(
            item_matches
                .into_iter()
                .map(|(id, title)| GraphQLLoreLinkTarget {
                    id,
                    title,
                    kind: GraphQLLoreLinkTargetKind::Item,
                }),
        );

        // Spec 025 (FR-024b/FR-030b): a non-DM author must not discover
        // GM-only ability names through the `[[` popover.
        let mut ability_query = world_abilities::table
            .filter(world_abilities::world_id.eq(world_id))
            .filter(world_abilities::name.ilike(&pattern))
            .into_boxed();
        if !caller_is_dm {
            ability_query = ability_query.filter(world_abilities::gm_only.eq(false));
        }
        let ability_matches = ability_query
            .select((world_abilities::id, world_abilities::name))
            .load::<(Uuid, String)>(&mut conn)?;
        results.extend(
            ability_matches
                .into_iter()
                .map(|(id, title)| GraphQLLoreLinkTarget {
                    id,
                    title,
                    kind: GraphQLLoreLinkTargetKind::Ability,
                }),
        );

        // Spec 105 (T064): scenes too; one hidden from players is offered
        // only to those who run the world.
        let mut scene_query = crate::schema::scenes::table
            .filter(crate::schema::scenes::world_id.eq(world_id))
            .filter(crate::schema::scenes::name.ilike(&pattern))
            .into_boxed();
        if !caller_is_dm {
            scene_query = scene_query.filter(crate::schema::scenes::hidden.eq(false));
        }
        let scene_matches = scene_query
            .select((crate::schema::scenes::scene_id, crate::schema::scenes::name))
            .load::<(Uuid, String)>(&mut conn)?;
        results.extend(
            scene_matches
                .into_iter()
                .map(|(id, title)| GraphQLLoreLinkTarget {
                    id,
                    title,
                    kind: GraphQLLoreLinkTargetKind::Scene,
                }),
        );

        // Spec 106 (US7): objectives, each hidden until shown, so a player
        // is offered only those shown to them.
        let reader = crate::markdown::links::LinkReader::for_viewer(
            &mut conn,
            Viewer::caller(user_id, is_admin),
            world_id,
        )?;
        let objective_matches = crate::schema::world_objectives::table
            .filter(crate::schema::world_objectives::world_id.eq(world_id))
            .filter(crate::schema::world_objectives::title.ilike(&pattern))
            .select((
                crate::schema::world_objectives::id,
                crate::schema::world_objectives::title,
            ))
            .load::<(Uuid, String)>(&mut conn)?;
        results.extend(
            objective_matches
                .into_iter()
                .filter(|(id, _)| reader.sees_objective(*id))
                .map(|(id, title)| GraphQLLoreLinkTarget {
                    id,
                    title,
                    kind: GraphQLLoreLinkTargetKind::Objective,
                }),
        );

        Ok::<_, diesel::result::Error>(results)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|_| Error::new("Failed to search lore link targets"))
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
        let mut conn = state
            .db_pool
            .get()
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        tokio::task::spawn_blocking(move || {
            world_lore_entries::table
                .filter(world_lore_entries::id.eq(lore_entry_id))
                .select(world_lore_entries::world_id)
                .first::<Uuid>(&mut conn)
                .optional()
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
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

    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    tokio::task::spawn_blocking(move || {
        world_lore_revisions::table
            .filter(world_lore_revisions::lore_entry_id.eq(lore_entry_id))
            .order(world_lore_revisions::created_at.desc())
            .select(LoreRevision::as_select())
            .load::<LoreRevision>(&mut conn)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|_| Error::new("Failed to load lore entry revisions"))
}

use crate::mcp::directive::mcp;

#[derive(Default)]
pub struct LoreQuery;

#[async_graphql::Object]
impl LoreQuery {
    /// Every lore entry in the world, visible to any member (FR-001).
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
    /// a stale/nonexistent slug (FR-014).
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
    /// the viewer may see it, recently changed first, at most 50.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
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

    /// Full revision history for a lore entry, newest first (FR-017).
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
mod tests {
    use super::*;
    use crate::test_support::{
        insert_test_user, insert_test_world, insert_test_world_member, test_app_state,
    };

    fn insert_lore_entry(
        conn: &mut diesel::PgConnection,
        world_id: Uuid,
        created_by: Uuid,
        title: &str,
        slug: &str,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let now = chrono::Utc::now().naive_utc();
        diesel::insert_into(world_lore_entries::table)
            .values((
                world_lore_entries::id.eq(id),
                world_lore_entries::world_id.eq(world_id),
                world_lore_entries::title.eq(title),
                world_lore_entries::slug.eq(slug),
                world_lore_entries::content.eq(""),
                world_lore_entries::created_by.eq(created_by),
                world_lore_entries::created_at.eq(now),
                world_lore_entries::updated_at.eq(now),
            ))
            .execute(conn)
            .expect("failed to insert test lore entry");
        id
    }

    /// FR-001: any world member sees the full roster, unfiltered by
    /// per-entry permission.
    #[tokio::test]
    async fn world_lore_entries_returns_all_entries_for_a_member() {
        let state = test_app_state();
        let mut conn = state.db_pool.get().unwrap();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_lore_entry(&mut conn, world_id, owner_id, "Entry A", "entry-a");
        insert_lore_entry(&mut conn, world_id, owner_id, "Entry B", "entry-b");
        drop(conn);

        let entries = world_lore_entries_impl(&state, owner_id, false, world_id)
            .await
            .expect("owner should list entries");
        assert_eq!(entries.len(), 2);
    }

    /// FR-015: a non-member is denied entirely.
    #[tokio::test]
    async fn world_lore_entries_rejects_non_member() {
        let state = test_app_state();
        let mut conn = state.db_pool.get().unwrap();
        let owner_id = insert_test_user(&mut conn);
        let outsider_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        drop(conn);

        let result = world_lore_entries_impl(&state, outsider_id, false, world_id).await;
        assert!(
            result.is_err(),
            "a non-member must not see the world's lore entries"
        );
    }

    /// FR-014: `lore_entry` returns `None` (not an error) for a
    /// nonexistent slug.
    #[tokio::test]
    async fn lore_entry_returns_none_for_missing_slug() {
        let state = test_app_state();
        let mut conn = state.db_pool.get().unwrap();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        drop(conn);

        let entry = lore_entry_impl(&state, owner_id, false, world_id, "does-not-exist")
            .await
            .expect("lookup should not error for a missing slug");
        assert!(entry.is_none());
    }

    /// FR-007a: `lore_link_targets` returns both a lore entry and an
    /// actor of the same title as distinct candidates.
    #[tokio::test]
    async fn lore_link_targets_disambiguates_same_title_across_kinds() {
        let state = test_app_state();
        let mut conn = state.db_pool.get().unwrap();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = crate::test_support::insert_test_scene(&mut conn, world_id, owner_id);
        insert_lore_entry(&mut conn, world_id, owner_id, "Ambiguous", "ambiguous");
        let now = chrono::Utc::now().naive_utc();
        diesel::insert_into(world_actors::table)
            .values((
                world_actors::origin.eq(crate::compendium::origin::ContentOrigin::Authored),
                world_actors::id.eq(Uuid::now_v7()),
                world_actors::world_id.eq(world_id),
                world_actors::scene_id.eq(scene_id),
                world_actors::actor_type.eq("npc"),
                world_actors::game_system_id.eq("generic"),
                world_actors::label.eq("Ambiguous"),
                world_actors::created_by.eq(owner_id),
                world_actors::owned_by.eq(owner_id),
                world_actors::is_public.eq(false),
                world_actors::is_npc.eq(true),
                world_actors::created_at.eq(now),
                world_actors::updated_at.eq(now),
            ))
            .execute(&mut conn)
            .unwrap();
        drop(conn);

        let targets = lore_link_targets_impl(&state, owner_id, false, world_id, "Ambig")
            .await
            .expect("search should succeed");
        assert_eq!(targets.len(), 2);
        assert!(
            targets
                .iter()
                .any(|t| t.kind == GraphQLLoreLinkTargetKind::LoreEntry)
        );
        assert!(
            targets
                .iter()
                .any(|t| t.kind == GraphQLLoreLinkTargetKind::Actor)
        );
    }

    /// FR-017: revision history is Viewer-or-above gated and newest first.
    #[tokio::test]
    async fn lore_entry_revisions_requires_at_least_viewer() {
        let state = test_app_state();
        let mut conn = state.db_pool.get().unwrap();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let entry_id = insert_lore_entry(&mut conn, world_id, owner_id, "Entry A", "entry-a");
        let outsider_id = insert_test_user(&mut conn);
        drop(conn);

        let denied = lore_entry_revisions_impl(&state, outsider_id, false, entry_id).await;
        assert!(denied.is_err(), "a non-member/non-viewer must be denied");

        let mut conn = state.db_pool.get().unwrap();
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        drop(conn);

        let allowed = lore_entry_revisions_impl(&state, player_id, false, entry_id).await;
        assert!(
            allowed.is_ok(),
            "a default-Viewer world member should be able to view history"
        );
    }

    /// FR-030: an ability appears as its own disambiguated autocomplete
    /// candidate, and FR-024b keeps GM-only names out of a non-DM's popover.
    #[tokio::test]
    async fn lore_link_targets_includes_abilities_and_hides_gm_only_from_players() {
        use crate::schema::world_abilities;
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = state.db_pool.get().unwrap();
        let owner_id = insert_test_user(&mut conn);
        let player_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        for (name, gm_only) in [("Zephyr Bolt", false), ("Zephyr Secret", true)] {
            diesel::insert_into(world_abilities::table)
                .values((
                    world_abilities::origin.eq(crate::compendium::origin::ContentOrigin::Authored),
                    world_abilities::world_id.eq(world_id),
                    world_abilities::name.eq(name),
                    world_abilities::classification.eq("spell"),
                    world_abilities::gm_only.eq(gm_only),
                    world_abilities::created_by.eq(owner_id),
                    world_abilities::updated_by.eq(owner_id),
                ))
                .execute(&mut conn)
                .expect("insert ability");
        }
        drop(conn);

        let dm_hits = lore_link_targets_impl(&state, owner_id, false, world_id, "Zephyr")
            .await
            .unwrap();
        let dm_titles: Vec<&str> = dm_hits.iter().map(|t| t.title.as_str()).collect();
        assert!(dm_titles.contains(&"Zephyr Bolt"));
        assert!(
            dm_titles.contains(&"Zephyr Secret"),
            "the DM sees their hidden ability"
        );
        assert!(
            dm_hits
                .iter()
                .any(|t| matches!(t.kind, GraphQLLoreLinkTargetKind::Ability))
        );

        let player_hits = lore_link_targets_impl(&state, player_id, false, world_id, "Zephyr")
            .await
            .unwrap();
        let player_titles: Vec<&str> = player_hits.iter().map(|t| t.title.as_str()).collect();
        assert!(player_titles.contains(&"Zephyr Bolt"));
        assert!(
            !player_titles.contains(&"Zephyr Secret"),
            "a GM-only ability name must not leak through the autocomplete"
        );
    }
}
