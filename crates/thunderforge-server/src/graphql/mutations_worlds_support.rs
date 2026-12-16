//! The reads and writes `mutations_worlds` shares.
//!
//! Split out so the resolvers file stays under its length budget; nothing
//! here is a decision of its own.

use uuid::Uuid;

use crate::models::World;

use super::STARTER_SCENE_NAME;

/// A world, as every world-setting resolver returns it.
pub(super) async fn world_by_id(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<World, sqlx::Error> {
    sqlx::query_as!(
        World,
        "SELECT id, name, description, game_system_id, interface_pack_id, created_by,
                updated_by, created_at, updated_at, session_notes,
                allow_player_created_actors, genie_resource_carryover_enabled,
                default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                allow_player_actor_art, rolls_cleared_at, players_recap,
                players_recap_updated_at, link_previews
         FROM worlds WHERE id = $1 LIMIT 1",
        world_id
    )
    .fetch_one(&mut *conn)
    .await
}

/// The whole of "a world exists": the row, its starter scene made active, and
/// whatever its system does when a world appears — in that order, on the
/// caller's transaction. One function, so every path that makes a world —
/// creating one, and rescuing a player's characters into one (spec 039) —
/// makes the same one. A system that could not set itself up should not leave
/// a half-made world behind, so its error rolls the caller back.
pub(crate) async fn insert_world(
    conn: &mut sqlx::PgConnection,
    world: &World,
    starter_scene_id: uuid::Uuid,
    now: chrono::NaiveDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO worlds (id, name, description, game_system_id, interface_pack_id,
             created_by, updated_by, created_at, updated_at, session_notes,
             allow_player_created_actors, genie_resource_carryover_enabled,
             default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
             allow_player_actor_art, rolls_cleared_at, players_recap,
             players_recap_updated_at, link_previews)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                 $17, $18, $19, $20)",
        world.id,
        world.name,
        world.description,
        world.game_system_id,
        world.interface_pack_id,
        world.created_by,
        world.updated_by,
        world.created_at,
        world.updated_at,
        world.session_notes,
        world.allow_player_created_actors,
        world.genie_resource_carryover_enabled,
        world.default_scene_grid_type,
        world.active_scene_id,
        world.auto_apply_npc_damage,
        world.allow_player_actor_art,
        world.rolls_cleared_at,
        world.players_recap,
        world.players_recap_updated_at,
        world.link_previews,
    )
    .execute(&mut *conn)
    .await?;

    sqlx::query!(
        r#"INSERT INTO scenes (scene_id, world_id, name, description, "type", grid_size,
               grid_type, width, height, metadata, owner_id, created_at, updated_at)
           VALUES ($1, $2, $3, NULL, 'battlemap', 5, 'square', 100, 100, NULL, $4, $5, $5)"#,
        starter_scene_id,
        world.id,
        STARTER_SCENE_NAME,
        world.created_by,
        now,
    )
    .execute(&mut *conn)
    .await?;

    sqlx::query!(
        "UPDATE worlds SET active_scene_id = $2 WHERE id = $1",
        world.id,
        starter_scene_id,
    )
    .execute(&mut *conn)
    .await?;

    crate::world_hooks::run_world_created_pg(
        conn,
        world.game_system_id.as_deref(),
        crate::world_hooks::WorldCreated {
            world_id: world.id,
            created_by: world.created_by,
        },
    )
    .await
}
