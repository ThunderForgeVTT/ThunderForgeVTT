//! World actor queries (spec 009: GM staging page's NPC roster).

use async_graphql::Context;

use crate::graphql::*;
use crate::mcp::directive::mcp;
use crate::state::AppState;

/// Testable core of `ActorQuery::world_actors`, split out so tests don't
/// need a GraphQL `Context` (see `mutations_assets.rs`'s `_impl` convention).
pub async fn world_actors_impl(
    state: &AppState,
    viewer: crate::auth::viewer::Viewer,
    world_id: uuid::Uuid,
) -> GraphQLResult<Vec<WorldActor>> {
    let (user_id, is_admin) = (viewer.user_id, viewer.is_admin);
    // 🔐 SECURITY: same visibility rule as `scenes(worldId)`.
    require_visible_world(state, user_id, is_admin, world_id).await?;

    // In the order they were made. Without an ORDER BY the rows came back in
    // whatever order the table happened to store them, so a party's list —
    // and who a shared reward's odd coin went to — changed from one read to
    // the next (spec 109 T043).
    let rows = sqlx::query_as!(
        WorldActor,
        r#"SELECT id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                  owned_by, is_public, is_npc, created_at, updated_at, description,
                  available_for_claim, is_unique, visible_to_players, art_locked,
                  origin AS "origin: crate::compendium::origin::ContentOrigin"
           FROM world_actors
           WHERE world_id = $1
           ORDER BY created_at, id"#,
        world_id
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load world actors"))?;

    // A hidden NPC is withheld from a player here, at the data boundary, not
    // by the roster that draws the list (owner decision 2026-09-15).
    let rows =
        crate::auth::npc_visibility::retain_visible_actors(state, viewer, world_id, rows).await?;

    // Spec 015 (contracts/graphql-moderation.md): a moderation-disabled
    // actor is excluded from every list query, for every caller.
    crate::moderation::filter_visible(state, "world_actor", rows, |a| a.id).await
}

/// Testable core of `ActorQuery::actor_system_data` — the read counterpart
/// to `update_actor_system_data` (graphql.rs's `ActorSystemDataMutation`).
///
/// Found missing while verifying the `pathfinder2e`/`genie` system packs'
/// NPC size-category feature end-to-end (spec 018): only a mutation existed
/// to *write* `world_actor_system_data`, no query existed to *read* it back
/// — the client-side `worldActorSystemDataCollection.ts` RxDB collection's
/// header comment claims "Automatic replication via GraphQL subscriptions"
/// but no replication was ever actually registered for it, so nothing in
/// the running app could ever populate an actor's ability/resource/
/// proficiency/trait data after the initial page load, for any system.
/// This query is the minimal fix: a direct, on-demand read, independent of
/// the (separately, still-unfixed) RxDB replication gap.
pub async fn actor_system_data_impl(
    state: &AppState,
    viewer: crate::auth::viewer::Viewer,
    actor_id: uuid::Uuid,
) -> GraphQLResult<Option<crate::models::ActorSystemData>> {
    let (user_id, is_admin) = (viewer.user_id, viewer.is_admin);

    // Look up the actor's world first so we can apply the same
    // membership-visibility rule every other actor-scoped read uses —
    // mirrors world_actors_impl's require_visible_world check.
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_one(&state.pg)
    .await
    .map_err(|_| Error::new("Actor not found"))?;

    require_visible_world(state, user_id, is_admin, world_id).await?;
    crate::auth::npc_visibility::require_actor_visible(state, viewer, actor_id).await?;

    let row = sqlx::query_as!(
        crate::models::ActorSystemData,
        "SELECT id, actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                trait_data, spell_data, created_by, updated_by, created_at, updated_at
         FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load actor system data"))?;

    Ok(row)
}

/// Everything one actor's system publishes about it, stored and derived.
///
/// One actor's values, in the sets a sheet lays out.
///
/// Mirrors `SheetDeclarations` in `apps/web/src/layout/types.ts` field for
/// field, deliberately: the renderer takes exactly this shape, and a wire type
/// that needed reshaping on arrival would be a place for the two to drift.
#[derive(async_graphql::SimpleObject, Debug, Clone, Default)]
pub struct GraphQLActorSheet {
    pub attributes: Vec<crate::graphql::queries::token_attributes::GraphQLDeclaredValue>,
    pub resources: Vec<crate::graphql::queries::token_attributes::GraphQLDeclaredValue>,
    pub skills: Vec<crate::graphql::queries::token_attributes::GraphQLDeclaredValue>,
    pub movement: Vec<crate::graphql::queries::token_attributes::GraphQLDeclaredValue>,
    pub derived: Vec<crate::graphql::queries::token_attributes::GraphQLDeclaredValue>,
    /// Everything a named set did not claim.
    pub other: Vec<crate::graphql::queries::token_attributes::GraphQLDeclaredValue>,
    /// Every value, in the system's own declaration order.
    pub all: Vec<crate::graphql::queries::token_attributes::GraphQLDeclaredValue>,
}

impl From<crate::declared_values::ActorSheetValues> for GraphQLActorSheet {
    fn from(sets: crate::declared_values::ActorSheetValues) -> Self {
        let convert = |values: Vec<thunderforge_canvas_core::system_rules::DeclaredValue>| {
            values
                .into_iter()
                .map(crate::graphql::queries::token_attributes::GraphQLDeclaredValue::from)
                .collect()
        };
        Self {
            attributes: convert(sets.attributes),
            resources: convert(sets.resources),
            skills: convert(sets.skills),
            movement: convert(sets.movement),
            derived: convert(sets.derived),
            other: convert(sets.other),
            all: convert(sets.all),
        }
    }
}

/// The read that makes Increment E reach a player. `tokenAttributes` answers
/// the same question for a scene's tokens, which is the canvas's need; a
/// character sheet has an actor and no token, and until now there was no way
/// to ask.
///
/// Same visibility rule as every other actor-scoped read.
pub async fn actor_sheet_values_impl(
    state: &AppState,
    viewer: crate::auth::viewer::Viewer,
    actor_id: uuid::Uuid,
) -> GraphQLResult<crate::declared_values::ActorSheetValues> {
    let (user_id, is_admin) = (viewer.user_id, viewer.is_admin);

    let found = sqlx::query!(
        "SELECT world_id, game_system_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_one(&state.pg)
    .await
    .map_err(|_| Error::new("Actor not found"))?;
    let (world_id, system_id) = (found.world_id, found.game_system_id);

    require_visible_world(state, user_id, is_admin, world_id).await?;
    crate::auth::npc_visibility::require_actor_visible(state, viewer, actor_id).await?;

    // An actor belonging to no system has nothing declared about it. Not an
    // error: a marker on a map is a real thing with no sheet.
    let Some(system_id) = system_id else {
        return Ok(crate::declared_values::ActorSheetValues::default());
    };

    let stored = sqlx::query!(
        "SELECT ability_data, resource_data, proficiency_data, trait_data
         FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load actor system data"))?;

    let slots = match stored {
        Some(row) => crate::declared_values::ActorSlots {
            ability_data: row.ability_data,
            resource_data: row.resource_data,
            proficiency_data: row.proficiency_data,
            trait_data: row.trait_data,
        },
        // A sheet nobody has filled in still has its tracks and its ladders —
        // the boxes exist whether or not any are ticked — so this resolves
        // against empty slots rather than returning nothing.
        None => crate::declared_values::ActorSlots::default(),
    };

    Ok(crate::declared_values::actor_sheet_values(
        &state.directories.systems_dir,
        &system_id,
        &slots,
    ))
}

/// The same read, flattened.
///
/// Kept because `actorDeclaredValues` is a shipped field and a caller that
/// wants one list should not have to reassemble it from six.
pub async fn actor_declared_values_impl(
    state: &AppState,
    viewer: crate::auth::viewer::Viewer,
    actor_id: uuid::Uuid,
) -> GraphQLResult<Vec<thunderforge_canvas_core::system_rules::DeclaredValue>> {
    let (user_id, is_admin) = (viewer.user_id, viewer.is_admin);
    Ok(actor_sheet_values_impl(
        state,
        crate::auth::viewer::Viewer::caller(user_id, is_admin),
        actor_id,
    )
    .await?
    .all)
}

/// Testable core of `ActorQuery::search_actors`. Server-side counterpart
/// to the client's FlexSearch index (`@/search/actorSearch.ts`) — a plain
/// case-insensitive substring match against `label`/`description`, for
/// callers that haven't mirrored the full roster locally. Same visibility
/// rule as `world_actors_impl`.
pub async fn search_actors_impl(
    state: &AppState,
    viewer: crate::auth::viewer::Viewer,
    world_id: uuid::Uuid,
    query: &str,
) -> GraphQLResult<Vec<WorldActor>> {
    let (user_id, is_admin) = (viewer.user_id, viewer.is_admin);
    require_visible_world(state, user_id, is_admin, world_id).await?;

    let pattern = format!("%{}%", query.replace('%', "\\%").replace('_', "\\_"));

    let rows = sqlx::query_as!(
        WorldActor,
        r#"SELECT id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                  owned_by, is_public, is_npc, created_at, updated_at, description,
                  available_for_claim, is_unique, visible_to_players, art_locked,
                  origin AS "origin: crate::compendium::origin::ContentOrigin"
           FROM world_actors
           WHERE world_id = $1 AND (label ILIKE $2 OR description ILIKE $2)"#,
        world_id,
        pattern
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to search world actors"))?;

    let rows =
        crate::auth::npc_visibility::retain_visible_actors(state, viewer, world_id, rows).await?;

    crate::moderation::filter_visible(state, "world_actor", rows, |a| a.id).await
}

#[derive(Default)]
pub struct ActorQuery;

#[async_graphql::Object]
impl ActorQuery {
    /// All actors (NPCs and player characters, distinguished by `isNpc`)
    /// belonging to a world, across every scene. World-scoped (not
    /// scene-scoped) to match how a GM staging page shows one roster for
    /// the whole world (research.md §2).
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_actors(
        &self,
        ctx: &Context<'_>,
        world_id: uuid::Uuid,
    ) -> GraphQLResult<Vec<GraphQLWorldActor>> {
        let state = app_state(ctx)?;
        authenticated_user(ctx)?;

        let actors = world_actors_impl(
            state,
            crate::auth::viewer::viewer_for(ctx, world_id).await?,
            world_id,
        )
        .await?;

        Ok(actors.into_iter().map(GraphQLWorldActor::from).collect())
    }

    /// Read an actor's system-specific data (ability/resource/proficiency/
    /// trait/spell_data) — the read counterpart to `updateActorSystemData`.
    /// Returns `null` if the actor has no system data row yet.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn actor_system_data(
        &self,
        ctx: &Context<'_>,
        actor_id: uuid::Uuid,
    ) -> GraphQLResult<Option<GraphQLActorSystemData>> {
        let state = app_state(ctx)?;
        authenticated_user(ctx)?;

        let row =
            actor_system_data_impl(state, crate::auth::viewer::reader(ctx)?, actor_id).await?;

        Ok(row.map(GraphQLActorSystemData::from))
    }

    /// Everything this actor's system publishes about it — the read a
    /// character sheet needs, where `tokenAttributes` answers for a scene.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn actor_declared_values(
        &self,
        ctx: &Context<'_>,
        actor_id: uuid::Uuid,
    ) -> GraphQLResult<Vec<crate::graphql::queries::token_attributes::GraphQLDeclaredValue>> {
        let state = app_state(ctx)?;
        authenticated_user(ctx)?;
        let values =
            actor_declared_values_impl(state, crate::auth::viewer::reader(ctx)?, actor_id).await?;
        Ok(values
            .into_iter()
            .map(crate::graphql::queries::token_attributes::GraphQLDeclaredValue::from)
            .collect())
    }

    /// The same values, already in the sets a sheet lays out.
    ///
    /// `actorDeclaredValues` sends one flat list, which left a renderer with
    /// six sets to fill and nothing to fill them from: everything a system
    /// published landed in `other`, so Forge's Attributes and Resources
    /// sections were empty for every system that has them.
    ///
    /// A value's set is a fact about which block of the manifest declared it,
    /// and the server is the side that reads the manifest. Producing the named
    /// sets and `all` in one pass is also what stops them disagreeing (T019h).
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn actor_sheet(
        &self,
        ctx: &Context<'_>,
        actor_id: uuid::Uuid,
    ) -> GraphQLResult<GraphQLActorSheet> {
        let state = app_state(ctx)?;
        authenticated_user(ctx)?;
        let sets =
            actor_sheet_values_impl(state, crate::auth::viewer::reader(ctx)?, actor_id).await?;
        Ok(GraphQLActorSheet::from(sets))
    }

    /// Server-side search pairing for the client's FlexSearch index —
    /// see `search_actors_impl`.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn search_actors(
        &self,
        ctx: &Context<'_>,
        world_id: uuid::Uuid,
        query: String,
    ) -> GraphQLResult<Vec<GraphQLWorldActor>> {
        let state = app_state(ctx)?;
        authenticated_user(ctx)?;

        let actors = search_actors_impl(
            state,
            crate::auth::viewer::viewer_for(ctx, world_id).await?,
            world_id,
            &query,
        )
        .await?;

        Ok(actors.into_iter().map(GraphQLWorldActor::from).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{actor_system_data_impl, search_actors_impl, world_actors_impl};
    use crate::compendium::origin::ContentOrigin;
    use crate::test_support::pg::{TestDb, insert_test_user, insert_test_world, test_db};
    use crate::test_support::test_app_state;

    fn insert_test_actor(
        conn: &mut TestDb,
        world_id: uuid::Uuid,
        scene_id: uuid::Uuid,
        owner_id: uuid::Uuid,
        is_npc: bool,
    ) -> uuid::Uuid {
        insert_test_actor_with_label(
            conn,
            world_id,
            scene_id,
            owner_id,
            is_npc,
            "Test Actor",
            None,
        )
    }

    fn insert_test_actor_with_label(
        conn: &mut TestDb,
        world_id: uuid::Uuid,
        scene_id: uuid::Uuid,
        owner_id: uuid::Uuid,
        is_npc: bool,
        label: &str,
        description: Option<&str>,
    ) -> uuid::Uuid {
        let label = label.to_string();
        let description = description.map(str::to_string);
        conn.run(move |c| {
            Box::pin(async move {
                let id = uuid::Uuid::now_v7();
                let now = chrono::Utc::now().naive_utc();
                sqlx::query!(
                    "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type,
                         game_system_id, label, description, created_by, owned_by, is_public,
                         is_npc, created_at, updated_at)
                     VALUES ($1, $2, $3, $4, $5, 'dnd5e', $6, $7, $8, $8, false, $9, $10, $10)",
                    ContentOrigin::Authored as ContentOrigin,
                    id,
                    world_id,
                    scene_id,
                    if is_npc { "npc" } else { "character" },
                    label,
                    description,
                    owner_id,
                    is_npc,
                    now,
                )
                .execute(c)
                .await
                .expect("failed to insert test actor");
                id
            })
        })
    }

    /// Spec 009 (T003): a world member sees the world's actors, including
    /// both NPC and non-NPC rows — `world_actors` returns the full set, the
    /// NPC-only filtering is a UI concern (contracts/world-actors-query.md).
    #[tokio::test]
    async fn world_actors_returns_npc_and_non_npc_rows_for_a_member() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = crate::test_support::pg::insert_test_scene(&mut conn, world_id, owner_id);
        insert_test_actor(&mut conn, world_id, scene_id, owner_id, true);
        insert_test_actor(&mut conn, world_id, scene_id, owner_id, false);

        let actors = world_actors_impl(
            &state,
            crate::auth::viewer::Viewer::caller(owner_id, false),
            world_id,
        )
        .await
        .expect("owner should be able to list actors");

        assert_eq!(actors.len(), 2);
        assert!(actors.iter().any(|a| a.is_npc));
        assert!(actors.iter().any(|a| !a.is_npc));
    }

    /// Spec 109 T043: the roster reads in the order its actors were made,
    /// even after the first one is edited. An edit writes a new row version
    /// after the others, so an unordered read put the first character last,
    /// and a shared reward's odd coin went to somebody else.
    #[tokio::test]
    async fn world_actors_read_in_the_order_they_were_made() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = crate::test_support::pg::insert_test_scene(&mut conn, world_id, owner_id);
        let made: Vec<uuid::Uuid> = ["Aria", "Bram", "Cole"]
            .into_iter()
            .map(|label| {
                insert_test_actor_with_label(
                    &mut conn, world_id, scene_id, owner_id, false, label, None,
                )
            })
            .collect();
        let first = made[0];
        conn.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "UPDATE world_actors SET description = 'edited' WHERE id = $1",
                    first
                )
                .execute(c)
                .await
            })
        })
        .expect("the first character is edited");

        let listed: Vec<uuid::Uuid> = world_actors_impl(
            &state,
            crate::auth::viewer::Viewer::caller(owner_id, false),
            world_id,
        )
        .await
        .expect("owner should be able to list actors")
        .into_iter()
        .map(|a| a.id)
        .collect();

        assert_eq!(listed, made);
    }

    /// Spec 009 (T003): a non-member/non-owner is rejected, matching
    /// `scenes(worldId)`'s existing visibility rule (research.md §2).
    #[tokio::test]
    async fn world_actors_rejects_non_member_non_owner() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let outsider_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let result = world_actors_impl(
            &state,
            crate::auth::viewer::Viewer::caller(outsider_id, false),
            world_id,
        )
        .await;

        assert!(
            result.is_err(),
            "a user with no ownership or world_members row must not see the world's actors"
        );
    }

    /// Server-side counterpart to the client's FlexSearch index: a
    /// case-insensitive substring match against label OR description.
    #[tokio::test]
    async fn search_actors_matches_label_or_description_case_insensitively() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = crate::test_support::pg::insert_test_scene(&mut conn, world_id, owner_id);
        insert_test_actor_with_label(
            &mut conn,
            world_id,
            scene_id,
            owner_id,
            true,
            "Bo Jangles",
            Some("A dancing skeleton bard"),
        );
        insert_test_actor_with_label(
            &mut conn,
            world_id,
            scene_id,
            owner_id,
            true,
            "Greta the Grim",
            None,
        );

        let by_label = search_actors_impl(
            &state,
            crate::auth::viewer::Viewer::caller(owner_id, false),
            world_id,
            "jangles",
        )
        .await
        .expect("owner should be able to search actors");
        assert_eq!(by_label.len(), 1);
        assert_eq!(by_label[0].label, "Bo Jangles");

        let by_description = search_actors_impl(
            &state,
            crate::auth::viewer::Viewer::caller(owner_id, false),
            world_id,
            "DANCING",
        )
        .await
        .expect("search should be case-insensitive");
        assert_eq!(by_description.len(), 1);
        assert_eq!(by_description[0].label, "Bo Jangles");

        let no_match = search_actors_impl(
            &state,
            crate::auth::viewer::Viewer::caller(owner_id, false),
            world_id,
            "nonexistent",
        )
        .await
        .expect("a query with no matches is not an error");
        assert!(no_match.is_empty());
    }

    /// Same visibility rule as `world_actors_rejects_non_member_non_owner`.
    #[tokio::test]
    async fn search_actors_rejects_non_member_non_owner() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let outsider_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let result = search_actors_impl(
            &state,
            crate::auth::viewer::Viewer::caller(outsider_id, false),
            world_id,
            "anything",
        )
        .await;

        assert!(
            result.is_err(),
            "a user with no ownership or world_members row must not be able to search the world's actors"
        );
    }

    /// Regression coverage for the missing read query found while verifying
    /// the pathfinder2e/genie packs' NPC size-category feature (spec 018):
    /// an actor with no `world_actor_system_data` row yet returns `None`,
    /// not an error.
    #[tokio::test]
    async fn actor_system_data_returns_none_when_no_row_exists() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = crate::test_support::pg::insert_test_scene(&mut conn, world_id, owner_id);
        let actor_id = insert_test_actor(&mut conn, world_id, scene_id, owner_id, true);

        let result = actor_system_data_impl(
            &state,
            crate::auth::viewer::Viewer::caller(owner_id, false),
            actor_id,
        )
        .await
        .expect("a member should be able to read (the absence of) actor system data");

        assert!(result.is_none());
    }

    /// The core fix: a row written the same way `updateActorSystemData`
    /// writes one (an upsert into `world_actor_system_data`) is readable
    /// back through `actor_system_data_impl` — e.g. an NPC's
    /// `trait_data.size_category`, which previously had no query path back
    /// to any client at all.
    #[tokio::test]
    async fn actor_system_data_returns_the_row_once_written() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = crate::test_support::pg::insert_test_scene(&mut conn, world_id, owner_id);
        let actor_id = insert_test_actor(&mut conn, world_id, scene_id, owner_id, true);

        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_actor_system_data (id, actor_id, game_system_id, trait_data,
                 created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, 'genie', $3, $4, $4, $5, $5)",
            uuid::Uuid::now_v7(),
            actor_id,
            serde_json::json!({"size_category": "colossal"}),
            owner_id,
            now,
        )
        .execute(&state.pg)
        .await
        .expect("failed to insert test actor system data");

        let result = actor_system_data_impl(
            &state,
            crate::auth::viewer::Viewer::caller(owner_id, false),
            actor_id,
        )
        .await
        .expect("a member should be able to read actor system data")
        .expect("the row that was just written should be found");

        assert_eq!(
            result.trait_data.unwrap()["size_category"],
            serde_json::json!("colossal")
        );
    }

    /// Same visibility rule as `world_actors_rejects_non_member_non_owner`.
    #[tokio::test]
    async fn actor_system_data_rejects_non_member_non_owner() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let outsider_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = crate::test_support::pg::insert_test_scene(&mut conn, world_id, owner_id);
        let actor_id = insert_test_actor(&mut conn, world_id, scene_id, owner_id, true);

        let result = actor_system_data_impl(
            &state,
            crate::auth::viewer::Viewer::caller(outsider_id, false),
            actor_id,
        )
        .await;

        assert!(
            result.is_err(),
            "a user with no ownership or world_members row must not be able to read the actor's system data"
        );
    }
}
