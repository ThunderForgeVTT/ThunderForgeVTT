//! GraphQL mutations for scene walls (Phase 6: Walls and Lighting; door
//! semantics and real-time NOTIFY added for native canvas authoring)

use async_graphql::{Context, Error, Result as GraphQLResult};
use chrono::Utc;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::graphql::{
    GraphQLCreateWallInput, GraphQLDoorState, GraphQLUpdateWallInput, GraphQLWall, app_state,
    authenticated_user,
};
use crate::models::Wall;
use crate::play_pause::gate::{refusal_or_pg, refuse_scene_if_paused_pg};
use crate::world::twins::is_dm_of_scene;
use crate::world_events::{EVENT_CODE_WALL_CHANGED, record_world_event_pg, world_id_for_scene_pg};

/// The scene a wall stands in, if the wall exists.
async fn scene_of_wall(
    conn: &mut PgConnection,
    wall_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT scene_id FROM walls WHERE wall_id = $1 LIMIT 1",
        wall_id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// Record a wall change, best-effort (`record_world_event_pg` logs failure).
async fn announce(
    conn: &mut PgConnection,
    action: &str,
    wall_id: Uuid,
    scene_id: Uuid,
    user_id: Uuid,
) {
    if let Ok(world_id) = world_id_for_scene_pg(conn, scene_id).await {
        let _ = record_world_event_pg(
            conn,
            world_id,
            EVENT_CODE_WALL_CHANGED,
            Some(serde_json::json!({
                "action": action,
                "wall_id": wall_id,
                "scene_id": scene_id,
            })),
            user_id,
        )
        .await;
    }
}

#[derive(Default)]
pub struct WallMutation;

#[async_graphql::Object]
impl WallMutation {
    /// Create a new wall on a scene (scene owner only)
    async fn create_wall(
        &self,
        ctx: &Context<'_>,
        input: GraphQLCreateWallInput,
    ) -> GraphQLResult<GraphQLWall> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let now = Utc::now().naive_utc();

        let wall_id = uuid::Uuid::now_v7();
        let scene_id = input.scene_id;
        let level_id = input.level_id;
        let x1 = input.x1;
        let y1 = input.y1;
        let x2 = input.x2;
        let y2 = input.y2;
        // A wall with no profile given is a wall: it stops sight and it stops
        // people. These defaults are deliberately the same pair the engine's
        // wall tool sends (`DRAWN_WALL_BLOCKS_*` in `systems/wall.rs`) —
        // a caller that omits the flags must not get a different wall
        // depending on which side of the bridge built it.
        let blocks_vision = input.blocks_vision.unwrap_or(true);
        let blocks_movement = input.blocks_movement.unwrap_or(true);
        let door_state = input
            .door_state
            .unwrap_or(GraphQLDoorState::None)
            .as_db_str()
            .to_string();
        let metadata = input.metadata.map(|j| j.0);

        let inserted_wall = async {
            let conn = &mut *conn;
            // 🔐 Authority to author content on a scene follows the world
            // role — the Owner and any GM, never a Player — not who happened
            // to create the scene. See `world_membership::is_dm_of_scene`.
            if !is_dm_of_scene(conn, user_id, is_admin, scene_id).await? {
                return Err(sqlx::Error::RowNotFound);
            }
            refuse_scene_if_paused_pg(conn, scene_id).await?;

            // A `NULL` level is left to the `fill_entry_level` trigger, which
            // puts the wall on the scene's entry level.
            let wall = sqlx::query_as!(
                Wall,
                "INSERT INTO walls (wall_id, scene_id, level_id, x1, y1, x2, y2,
                     blocks_vision, blocks_movement, door_state, metadata,
                     created_by, updated_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12, $13, $13)
                 RETURNING wall_id, scene_id, x1, y1, x2, y2, blocks_vision, blocks_movement,
                   door_state, metadata, created_by, updated_by, created_at, updated_at,
                   locked, secret, level_id",
                wall_id,
                scene_id,
                level_id,
                x1,
                y1,
                x2,
                y2,
                blocks_vision,
                blocks_movement,
                door_state,
                metadata,
                user_id,
                now,
            )
            .fetch_one(&mut *conn)
            .await?;

            announce(conn, "created", wall_id, scene_id, user_id).await;

            Ok::<_, sqlx::Error>(wall)
        }
        .await
        .map_err(|e| {
            refusal_or_pg(
                e,
                "Failed to create wall (scene not found or not owned by you)",
            )
        })?;

        Ok(GraphQLWall::from(inserted_wall))
    }

    /// Update an existing wall (scene owner only)
    async fn update_wall(
        &self,
        ctx: &Context<'_>,
        wall_id: uuid::Uuid,
        input: GraphQLUpdateWallInput,
    ) -> GraphQLResult<GraphQLWall> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let update_data = crate::models::WallUpdate {
            x1: input.x1,
            y1: input.y1,
            x2: input.x2,
            y2: input.y2,
            blocks_vision: input.blocks_vision,
            blocks_movement: input.blocks_movement,
            door_state: input.door_state.map(|d| d.as_db_str().to_string()),
            metadata: input.metadata.map(|j| j.0),
            updated_by: user_id,
            // Not settable through the generic wall update. Lock and secret
            // are door properties with their own GM-only mutations, so that
            // there is one authorization path for them rather than two.
            locked: None,
            secret: None,
        };

        let updated_wall = async {
            let conn = &mut *conn;
            // 🔐 Authority to author content on a scene follows the world
            // role — the Owner and any GM, never a Player — not who happened
            // to create the scene. See `world_membership::is_dm_of_scene`.
            let scene_id = scene_of_wall(conn, wall_id).await?;
            let authorized = match scene_id {
                Some(scene_id) => is_dm_of_scene(conn, user_id, is_admin, scene_id).await?,
                None => false,
            };
            if !authorized {
                return Err(sqlx::Error::RowNotFound);
            }
            if let Some(scene_id) = scene_id {
                refuse_scene_if_paused_pg(conn, scene_id).await?;
            }

            // A field left out of the input keeps its value (the changeset
            // the Diesel version used skipped `None`s the same way).
            let u = update_data;
            let wall = sqlx::query_as!(
                Wall,
                "UPDATE walls SET
                     x1 = COALESCE($2, x1),
                     y1 = COALESCE($3, y1),
                     x2 = COALESCE($4, x2),
                     y2 = COALESCE($5, y2),
                     blocks_vision = COALESCE($6, blocks_vision),
                     blocks_movement = COALESCE($7, blocks_movement),
                     door_state = COALESCE($8, door_state),
                     metadata = COALESCE($9, metadata),
                     updated_by = $10,
                     locked = COALESCE($11, locked),
                     secret = COALESCE($12, secret)
                 WHERE wall_id = $1
                 RETURNING wall_id, scene_id, x1, y1, x2, y2, blocks_vision, blocks_movement,
                   door_state, metadata, created_by, updated_by, created_at, updated_at,
                   locked, secret, level_id",
                wall_id,
                u.x1,
                u.y1,
                u.x2,
                u.y2,
                u.blocks_vision,
                u.blocks_movement,
                u.door_state,
                u.metadata,
                u.updated_by,
                u.locked,
                u.secret,
            )
            .fetch_one(&mut *conn)
            .await?;

            announce(conn, "updated", wall_id, wall.scene_id, user_id).await;

            Ok::<_, sqlx::Error>(wall)
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to update wall (not found or not owned by you)"))?;

        Ok(GraphQLWall::from(updated_wall))
    }

    /// Delete a wall (scene owner only)
    async fn delete_wall(&self, ctx: &Context<'_>, wall_id: uuid::Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let deleted = async {
            let conn = &mut *conn;
            // Look up the scene before deleting so we still have it for the NOTIFY payload.
            let scene_id = scene_of_wall(conn, wall_id).await?;

            // 🔐 Authority to author content on a scene follows the world
            // role — the Owner and any GM, never a Player — not who happened
            // to create the scene. See `world_membership::is_dm_of_scene`.
            let authorized = match scene_id {
                Some(scene_id) => is_dm_of_scene(conn, user_id, is_admin, scene_id).await?,
                None => false,
            };
            if !authorized {
                // Nothing was deleted, which is what an unauthorized
                // caller has always been told — the refusal reads the
                // same as "no such wall" and leaks nothing either way.
                return Ok(0);
            }
            if let Some(scene_id) = scene_id {
                refuse_scene_if_paused_pg(conn, scene_id).await?;
            }

            let deleted_count = sqlx::query!("DELETE FROM walls WHERE wall_id = $1", wall_id)
                .execute(&mut *conn)
                .await?
                .rows_affected();

            if deleted_count > 0
                && let Some(scene_id) = scene_id
            {
                announce(conn, "deleted", wall_id, scene_id, user_id).await;
            }

            Ok::<_, sqlx::Error>(deleted_count)
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to delete wall"))?;

        Ok(deleted > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule every wall mutation (`create_wall`/`update_wall`/`delete_wall`) now asks, in the one place they all ask
    /// it: authority to author content on a scene is the caller's **world
    /// role** — Owner or GM — not who happened to create the scene.
    ///
    /// This replaces `wall_mutations_are_scoped_to_scene_owner`, which asserted the old rule faithfully.
    /// That rule was the bug: two people both holding GM authority in one
    /// world, writing to one scene, had exactly half the writes refused,
    /// because whichever of them had not created the scene was refused every
    /// time. Both directions of that break are asserted below, along with the
    /// two answers that must stay refusals — a GM's new authority must not
    /// leak down to Players or out to non-members.
    #[tokio::test]
    async fn wall_authority_follows_the_world_role_not_the_scene_creator() {
        use crate::test_support::pg::{
            insert_test_scene_named, insert_test_user, insert_test_world, insert_test_world_member,
            test_db,
        };

        let state = crate::test_support::test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

        let gm_id = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world_id, gm_id, "GM");
        let player_id = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world_id, player_id, "Player");
        let stranger_id = insert_test_user(&mut db);

        // Two scenes in the same world, created by two different people.
        // Under the old rule each of them was an island.
        let owners_scene = insert_test_scene_named(&mut db, world_id, owner_id, "Owner's Scene");
        let gms_scene = insert_test_scene_named(&mut db, world_id, gm_id, "GM's Scene");

        let mut conn = state.pg.acquire().await.unwrap();
        assert!(
            is_dm_of_scene(&mut conn, gm_id, false, owners_scene)
                .await
                .unwrap(),
            "a member promoted to GM must be able to edit walls on a scene the Owner created"
        );
        assert!(
            is_dm_of_scene(&mut conn, owner_id, false, gms_scene)
                .await
                .unwrap(),
            "the world's Owner must be able to edit walls on a scene a GM created"
        );
        assert!(
            !is_dm_of_scene(&mut conn, player_id, false, owners_scene)
                .await
                .unwrap(),
            "a plain Player must not gain content authority from world membership"
        );
        assert!(
            !is_dm_of_scene(&mut conn, stranger_id, false, owners_scene)
                .await
                .unwrap(),
            "a non-member must not be able to edit walls in this world at all"
        );
    }

    #[test]
    fn door_state_round_trips_through_db_string_representation() {
        for state in [
            GraphQLDoorState::None,
            GraphQLDoorState::Open,
            GraphQLDoorState::Closed,
        ] {
            assert_eq!(GraphQLDoorState::from_db_str(state.as_db_str()), state);
        }

        // Unknown stored values fall back to "no door" rather than panicking.
        assert_eq!(
            GraphQLDoorState::from_db_str("garbage"),
            GraphQLDoorState::None
        );
    }
}
