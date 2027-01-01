//! Spec 010: actor creation and field-editing mutations (`createActor`,
//! `updateActor`). See contracts/actor-crud.md.

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult};
use sqlx::{Connection as _, PgConnection};

use crate::auth::actor_permissions::require_actor_permission;
use crate::auth::world_membership::is_dm_of_world;
use crate::compendium::origin::ContentOrigin;
use crate::graphql::mutations_actor_conversion::{
    ONLY_THE_GAME_MASTER, announce_converted, convert_locked, lock_actor,
};
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::graphql::types::ActorPermissionLevel;
use crate::graphql::{GraphQLWorldActor, app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::WorldActor;
use crate::play_pause::gate::refuse_world_if_paused;
use crate::state::AppState;

#[derive(InputObject, Debug, Clone)]
pub struct CreateActorInput {
    pub world_id: uuid::Uuid,
    pub label: String,
    pub is_npc: bool,
    pub actor_type: Option<String>,
    pub game_system_id: Option<String>,
    pub description: Option<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct UpdateActorInput {
    pub actor_id: uuid::Uuid,
    pub label: Option<String>,
    pub is_npc: Option<bool>,
    pub actor_type: Option<String>,
    pub description: Option<String>,
}

/// Testable core of `ActorMutation::create_actor`, split out so tests
/// don't need a GraphQL `Context` (see `mutations_assets.rs`'s `_impl`
/// convention). DM-only (FR-019); `scene_id` defaults to the target
/// world's earliest-created scene (research.md §6).
pub async fn create_actor_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    input: CreateActorInput,
) -> GraphQLResult<WorldActor> {
    if !is_dm_of_world(state, user_id, is_admin, input.world_id).await? {
        return Err(Error::new("Only the DM (Owner or GM) may create actors"));
    }
    refuse_world_if_paused(state, input.world_id).await?;

    let world_id = input.world_id;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let actor_type = input.actor_type.clone().unwrap_or_else(|| {
        if input.is_npc {
            "npc".to_string()
        } else {
            "character".to_string()
        }
    });
    let label = input.label.clone();
    let is_npc = input.is_npc;
    // The `actor_system_type_consistency` DB check requires a non-null
    // `game_system_id` for "npc"/"character" actor types (only
    // hazard/prop/light_source require it to be null) — default to a
    // generic placeholder when the caller doesn't supply one, since this
    // feature doesn't ask the DM to pick a game system up front.
    // The actor takes its world's system, resolved below where a connection
    // is available. A caller may name one, but only the world's own: see the
    // refusal there.
    //
    // It used to fall straight to "generic", which is a system nothing
    // declares — so every actor created through the compendium published no
    // values and rendered an empty sheet, whatever its world was playing.
    // Invisible until spec 032 made a sheet out of what a system declares:
    // before that the only sheet was Genie's hand-written one, which read the
    // actor's stored slots directly and never asked what system it was.
    let requested_system_id = input.game_system_id.clone();
    let description = input.description.clone();

    let world_system_id = sqlx::query_scalar!(
        "SELECT game_system_id FROM worlds WHERE id = $1 LIMIT 1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await
    .ok()
    .flatten()
    .flatten();

    // A character on a system its world does not play gets that system's
    // sheet beside the world's session panel, rolls and statuses: two
    // rulesets on one table, and nothing on screen says so. The app's own
    // dialogs never name a system, so this only ever refuses a direct
    // call — which is where the mismatch came from when it happened.
    //
    // A world that has chosen nothing has nothing to disagree with.
    //
    // TODO(system-conversion): bringing a character over from another
    // system is wanted, as a deliberate conversion with its own flow (see
    // MVP.md, Post-MVP). When that exists it is the way across; this
    // refusal stays for everything else.
    if let (Some(chosen), Some(world_system)) = (&requested_system_id, &world_system_id)
        && chosen != world_system
    {
        return Err(Error::new(format!(
            "This world plays \"{world_system}\"; a character cannot be created \
             in it on \"{chosen}\""
        )));
    }

    let game_system_id = Some(
        requested_system_id
            .or(world_system_id)
            // A world that has itself chosen nothing. The DB check
            // requires a non-null id for npc/character actors, so this is
            // the placeholder of last resort rather than a default anyone
            // picked.
            .unwrap_or_else(|| "generic".to_string()),
    );

    let scene_id = sqlx::query_scalar!(
        "SELECT scene_id FROM scenes WHERE world_id = $1 ORDER BY created_at ASC LIMIT 1",
        world_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("World has no scenes to assign the new actor to"))?;

    // Made here, by a person: authored (spec 048 FR-033a). An NPC is hidden
    // from players until its Game Master shows it, and is not a named
    // individual until its Game Master says so.
    sqlx::query_as!(
        WorldActor,
        r#"INSERT INTO world_actors
               (origin, world_id, scene_id, actor_type, game_system_id, label, created_by,
                owned_by, is_public, is_npc, description, visible_to_players, is_unique)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $7, false, $8, $9, false, false)
           RETURNING id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                     owned_by, is_public, is_npc, created_at, updated_at, description,
                     available_for_claim, is_unique, visible_to_players, art_locked,
                     origin AS "origin: ContentOrigin""#,
        ContentOrigin::Authored as ContentOrigin,
        world_id,
        scene_id,
        actor_type,
        game_system_id,
        label,
        user_id,
        is_npc,
        description,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to create actor: {e}")))
}

/// Testable core of `ActorMutation::update_actor`. Requires Editor or
/// Owner effective permission (FR-010, FR-011).
pub async fn update_actor_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    input: UpdateActorInput,
) -> GraphQLResult<WorldActor> {
    require_actor_permission(
        state,
        user_id,
        is_admin,
        input.actor_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Actor(input.actor_id)).await?;

    let actor_id = input.actor_id;
    // Asked before a connection is held; used only if the kind changes.
    let runs_the_world = match input.is_npc {
        None => false,
        Some(_) => {
            let world_id =
                sqlx::query_scalar!("SELECT world_id FROM world_actors WHERE id = $1", actor_id)
                    .fetch_optional(&state.pg)
                    .await
                    .map_err(|_| Error::new("Failed to load actor"))?
                    .ok_or_else(|| Error::new("Actor not found"))?;
            is_dm_of_world(state, user_id, is_admin, world_id).await?
        }
    };
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let failed = |e: sqlx::Error| Error::new(format!("Failed to update actor: {e}"));
    let mut tx = conn.begin().await.map_err(failed)?;

    let mut existing = lock_actor(&mut tx, actor_id).await?;
    let was_npc = existing.is_npc;
    let mut actor_type = input.actor_type;
    // Spec 132: a change of kind goes the one way there is.
    if let Some(is_npc) = input.is_npc.filter(|asked| *asked != was_npc) {
        if !runs_the_world {
            return Err(Error::new(ONLY_THE_GAME_MASTER));
        }
        existing = convert_locked(&mut tx, existing, is_npc).await?;
        actor_type = None;
    }

    // Spec 105 (T062): a description's `[[links]]`, as its writer sees.
    if let Some(text) = input.description.as_deref() {
        crate::markdown::links::save_links_pg(
            &mut tx,
            existing.world_id,
            crate::markdown::links::LinkSource::Actor(actor_id),
            text,
            crate::auth::viewer::Viewer::caller(user_id, is_admin),
        )
        .await
        .map_err(|e| Error::new(format!("Failed to save the description's links: {e}")))?;
    }
    let actor = sqlx::query_as!(
        WorldActor,
        r#"UPDATE world_actors SET label = $2, actor_type = $3, description = $4, updated_at = $5
           WHERE id = $1
           RETURNING id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                     owned_by, is_public, is_npc, created_at, updated_at, description,
                     available_for_claim, is_unique, visible_to_players, art_locked,
                     origin AS "origin: ContentOrigin""#,
        actor_id,
        input.label.unwrap_or(existing.label),
        actor_type.unwrap_or(existing.actor_type),
        input.description.or(existing.description),
        chrono::Utc::now().naive_utc(),
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(failed)?;
    tx.commit().await.map_err(failed)?;

    if actor.is_npc != was_npc {
        announce_converted(&mut conn, actor.world_id, actor_id, user_id).await;
    }
    Ok(actor)
}

/// Testable core of `ActorMutation::set_actor_visible_to_players`: a Game
/// Master shows an NPC to the players of its world, or hides it again (owner
/// decision 2026-09-15). A player character is seen by everyone and has no
/// such setting, so asking to change one is refused rather than recorded.
///
/// The announcement is the sheet-changed nudge `setActorUnique` sends, which
/// carries the actor's id and nothing else, never the name.
///
/// And, since showing an NPC also shows its tokens' names (owner decision
/// 2026-09-15, `auth::npc_visibility`), the token-changed nudge for every
/// scene the creature stands on and the combat-changed nudge for a fight it
/// is in — the two a client re-reads its board and its tracker on. Without
/// them a revealed NPC would keep reading "Unknown" until a reload. Both
/// carry ids only.
/// Tells every seat to re-read what this creature's tokens are called: the
/// board (token-changed, per scene it stands on) and the tracker
/// (combat-changed, for the world's running fight). Ids only, never a name.
pub(super) async fn announce_names_changed(
    conn: &mut PgConnection,
    world_id: uuid::Uuid,
    actor_id: uuid::Uuid,
    user_id: uuid::Uuid,
) {
    let placed = sqlx::query!(
        "SELECT token_id, scene_id FROM tokens WHERE actor_id = $1",
        actor_id
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap_or_default();
    let mut announced = std::collections::HashSet::new();
    for row in placed {
        if !announced.insert(row.scene_id) {
            continue;
        }
        let _ = crate::world_events::record_world_event_pg(
            conn,
            world_id,
            crate::world_events::EVENT_CODE_TOKEN_CHANGED,
            Some(serde_json::json!({
                "action": "updated",
                "token_id": row.token_id,
                "scene_id": row.scene_id,
            })),
            user_id,
        )
        .await;
    }

    if let Ok(Some(combat_id)) = sqlx::query_scalar!(
        "SELECT id FROM world_combats WHERE world_id = $1 AND ended_at IS NULL LIMIT 1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await
    {
        let _ = crate::world_events::record_world_event_pg(
            conn,
            world_id,
            crate::world_events::EVENT_CODE_COMBAT_CHANGED,
            Some(serde_json::json!({ "combatId": combat_id })),
            user_id,
        )
        .await;
    }
}

pub async fn set_actor_visible_to_players_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    actor_id: uuid::Uuid,
    visible: bool,
) -> GraphQLResult<WorldActor> {
    let found = sqlx::query!(
        "SELECT world_id, is_npc FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load actor"))?;

    // Not the Game Master: answered as if the actor were not there, since a
    // player may not know a hidden NPC exists.
    let Some(found) = found else {
        return Err(Error::new("Actor not found"));
    };
    let (world_id, is_npc) = (found.world_id, found.is_npc);
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new("Actor not found"));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    crate::play_pause::gate::refuse_if_paused_pg(&mut conn, world_id).await?;
    if !is_npc {
        return Err(Error::new(
            "Only an NPC can be hidden from players; every player sees the characters",
        ));
    }
    let actor = sqlx::query_as!(
        WorldActor,
        r#"UPDATE world_actors SET visible_to_players = $2, updated_at = $3 WHERE id = $1
           RETURNING id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                     owned_by, is_public, is_npc, created_at, updated_at, description,
                     available_for_claim, is_unique, visible_to_players, art_locked,
                     origin AS "origin: ContentOrigin""#,
        actor_id,
        visible,
        chrono::Utc::now().naive_utc(),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to change the actor: {e}")))?;
    let _ = crate::world_events::record_world_event_pg(
        &mut conn,
        world_id,
        crate::world_events::EVENT_CODE_ACTOR_SHEET_CHANGED,
        Some(serde_json::json!({
            "action": "changed",
            "actorId": actor_id,
            "dataType": "visible_to_players",
        })),
        user_id,
    )
    .await;
    announce_names_changed(&mut conn, world_id, actor_id, user_id).await;
    Ok(actor)
}

/// Testable core of `ActorMutation::set_actor_art_locked`: spec 044 FR-030b.
/// A Game Master locks one character's look, so the player holding it may no
/// longer change its portrait or token (`auth::actor_imagery`), whatever the
/// world setting says. Locking changes no image, and the Game Master's own
/// authority over the art is untouched.
///
/// Answered as not found for anyone else, as `setActorVisibleToPlayers` is.
pub async fn set_actor_art_locked_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    actor_id: uuid::Uuid,
    locked: bool,
) -> GraphQLResult<WorldActor> {
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load actor"))?
    .ok_or_else(|| Error::new("Actor not found"))?;
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new("Actor not found"));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    crate::play_pause::gate::refuse_if_paused_pg(&mut conn, world_id).await?;
    let actor = sqlx::query_as!(
        WorldActor,
        r#"UPDATE world_actors SET art_locked = $2, updated_at = $3 WHERE id = $1
           RETURNING id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                     owned_by, is_public, is_npc, created_at, updated_at, description,
                     available_for_claim, is_unique, visible_to_players, art_locked,
                     origin AS "origin: ContentOrigin""#,
        actor_id,
        locked,
        chrono::Utc::now().naive_utc(),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to change the actor: {e}")))?;
    // The holder's page re-reads on it, so its "Build look" appears or
    // goes without a reload. Ids only.
    let _ = crate::world_events::record_world_event_pg(
        &mut conn,
        world_id,
        crate::world_events::EVENT_CODE_ACTOR_SHEET_CHANGED,
        Some(serde_json::json!({
            "action": "changed",
            "actorId": actor_id,
            "dataType": "art_locked",
        })),
        user_id,
    )
    .await;
    Ok(actor)
}

#[derive(Default)]
pub struct ActorMutation;

#[async_graphql::Object]
impl ActorMutation {
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn create_actor(
        &self,
        ctx: &Context<'_>,
        input: CreateActorInput,
    ) -> GraphQLResult<GraphQLWorldActor> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        create_actor_impl(state, auth_user.user_id, auth_user.is_admin, input)
            .await
            .map(GraphQLWorldActor::from)
    }

    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn update_actor(
        &self,
        ctx: &Context<'_>,
        input: UpdateActorInput,
    ) -> GraphQLResult<GraphQLWorldActor> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        update_actor_impl(state, auth_user.user_id, auth_user.is_admin, input)
            .await
            .map(GraphQLWorldActor::from)
    }

    /// Show an NPC to the players of its world, or hide it from them. Game
    /// Master only. A hidden NPC reaches no player's actor list, search or
    /// by-id read; its tokens' names follow their own setting either way.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn set_actor_visible_to_players(
        &self,
        ctx: &Context<'_>,
        actor_id: uuid::Uuid,
        visible: bool,
    ) -> GraphQLResult<GraphQLWorldActor> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        set_actor_visible_to_players_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            actor_id,
            visible,
        )
        .await
        .map(GraphQLWorldActor::from)
    }

    /// Lock one character's look against its player, or unlock it. Game
    /// Master only; changes no image.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn set_actor_art_locked(
        &self,
        ctx: &Context<'_>,
        actor_id: uuid::Uuid,
        locked: bool,
    ) -> GraphQLResult<GraphQLWorldActor> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        set_actor_art_locked_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            actor_id,
            locked,
        )
        .await
        .map(GraphQLWorldActor::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pg::{
        TestDb, insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
        test_db,
    };
    use crate::test_support::test_app_state;

    /// FR-019: the DM (Owner via `worlds.created_by` fallback) can create
    /// an actor, and it lands on the world's default (earliest) scene.
    #[tokio::test]
    async fn dm_can_create_actor_on_default_scene() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);

        let actor = create_actor_impl(
            &state,
            owner_id,
            false,
            CreateActorInput {
                world_id,
                label: "Bo Jangles".to_string(),
                is_npc: true,
                actor_type: None,
                game_system_id: None,
                description: None,
            },
        )
        .await
        .expect("DM should be able to create an actor");

        assert_eq!(actor.label, "Bo Jangles");
        assert_eq!(actor.scene_id, scene_id);
        assert!(actor.is_npc);
    }

    fn set_world_system(db: &mut TestDb, world_id: uuid::Uuid, system: &str) {
        let system = system.to_string();
        db.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "UPDATE worlds SET game_system_id = $2 WHERE id = $1",
                    world_id,
                    system
                )
                .execute(c)
                .await
                .expect("set the world's system");
            })
        });
    }

    fn a_character_on(world_id: uuid::Uuid, system: Option<&str>) -> CreateActorInput {
        CreateActorInput {
            world_id,
            label: "Barefoot".to_string(),
            is_npc: false,
            actor_type: None,
            game_system_id: system.map(str::to_string),
            description: None,
        }
    }

    /// A character cannot be made on a system its world does not play, and
    /// the refusal leaves nothing behind. Naming the world's own system, or
    /// none, both land on the world's.
    #[tokio::test]
    async fn a_character_must_be_on_its_worlds_system() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_scene(&mut conn, world_id, owner_id);
        set_world_system(&mut conn, world_id, "roll_for_shoes");

        let refusal = create_actor_impl(
            &state,
            owner_id,
            false,
            a_character_on(world_id, Some("dnd5e")),
        )
        .await
        .expect_err("a 5e character in a Roll for Shoes world");
        assert!(
            refusal.message.contains("roll_for_shoes") && refusal.message.contains("dnd5e"),
            "the refusal names both systems: {}",
            refusal.message
        );

        let left_behind: i64 = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "n!" FROM world_actors WHERE world_id = $1"#,
            world_id
        )
        .fetch_one(&state.pg)
        .await
        .unwrap();
        assert_eq!(left_behind, 0, "a refused character is not stored");

        for named in [Some("roll_for_shoes"), None] {
            let actor = create_actor_impl(&state, owner_id, false, a_character_on(world_id, named))
                .await
                .expect("the world's own system is accepted");
            assert_eq!(actor.game_system_id.as_deref(), Some("roll_for_shoes"));
        }
    }

    /// A world that has chosen no system has nothing to disagree with.
    #[tokio::test]
    async fn a_world_without_a_system_takes_the_one_named() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_scene(&mut conn, world_id, owner_id);

        let actor = create_actor_impl(
            &state,
            owner_id,
            false,
            a_character_on(world_id, Some("dnd5e")),
        )
        .await
        .expect("nothing to conflict with");
        assert_eq!(actor.game_system_id.as_deref(), Some("dnd5e"));
    }

    /// FR-019: a Player-role (non-DM) caller is rejected.
    #[tokio::test]
    async fn non_dm_cannot_create_actor() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_scene(&mut conn, world_id, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        let result = create_actor_impl(
            &state,
            player_id,
            false,
            CreateActorInput {
                world_id,
                label: "Should not exist".to_string(),
                is_npc: true,
                actor_type: None,
                game_system_id: None,
                description: None,
            },
        )
        .await;

        assert!(
            result.is_err(),
            "a Player-role caller must not be able to create actors"
        );
    }

    /// FR-010/FR-011: Editor and Owner can update; Viewer (default) cannot.
    #[tokio::test]
    async fn update_actor_requires_editor_or_owner() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_scene(&mut conn, world_id, owner_id);

        let actor = create_actor_impl(
            &state,
            owner_id,
            false,
            CreateActorInput {
                world_id,
                label: "Original Name".to_string(),
                is_npc: true,
                actor_type: None,
                game_system_id: None,
                description: None,
            },
        )
        .await
        .expect("DM should be able to create an actor");

        let mut conn = test_db();
        let viewer_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, viewer_id, "Player");

        let viewer_result = update_actor_impl(
            &state,
            viewer_id,
            false,
            UpdateActorInput {
                actor_id: actor.id,
                label: Some("Hacked Name".to_string()),
                is_npc: None,
                actor_type: None,
                description: None,
            },
        )
        .await;
        assert!(
            viewer_result.is_err(),
            "a default-Viewer caller must not be able to update the actor"
        );

        let owner_result = update_actor_impl(
            &state,
            owner_id,
            false,
            UpdateActorInput {
                actor_id: actor.id,
                label: Some("Updated By DM".to_string()),
                is_npc: None,
                actor_type: None,
                description: None,
            },
        )
        .await
        .expect("the DM (implicit Owner) should be able to update the actor");
        assert_eq!(owner_result.label, "Updated By DM");
    }
}
