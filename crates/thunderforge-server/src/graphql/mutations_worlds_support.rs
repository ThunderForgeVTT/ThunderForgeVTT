//! Spec 109: the reads `mutations_worlds` shares, through sqlx.
//!
//! Split out so the resolvers file stays under its length budget; nothing
//! here is a decision of its own.

use uuid::Uuid;

use crate::graphql::queries::world_content::{
    GraphQLContentCount, GraphQLContentInventory, digest_of,
};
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

/// `graphql::queries::world_content::inventory_of` through sqlx: a twin of
/// another area's read (area E), for `updateWorldGameSystem`. TODO(109):
/// switch to that area's own twin and delete this one (T031).
pub(super) async fn inventory_of(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_id: Uuid,
    target_system_id: Option<&str>,
) -> Result<GraphQLContentInventory, sqlx::Error> {
    let actors = sqlx::query!(
        r#"SELECT game_system_id, count(*) AS "count!" FROM world_actors
           WHERE world_id = $1 GROUP BY game_system_id"#,
        world_id
    )
    .fetch_all(&mut *conn)
    .await?;

    let abilities: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM world_abilities WHERE world_id = $1"#,
        world_id
    )
    .fetch_one(&mut *conn)
    .await?;

    let items: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM world_items WHERE world_id = $1"#,
        world_id
    )
    .fetch_one(&mut *conn)
    .await?;

    let mut counts: Vec<GraphQLContentCount> = actors
        .into_iter()
        .map(|row| GraphQLContentCount {
            kind: "actors".to_string(),
            system_id: row.game_system_id,
            count: row.count as i32,
        })
        .collect();

    if abilities > 0 {
        counts.push(GraphQLContentCount {
            kind: "abilities".to_string(),
            system_id: None,
            count: abilities as i32,
        });
    }
    if items > 0 {
        counts.push(GraphQLContentCount {
            kind: "items".to_string(),
            system_id: None,
            count: items as i32,
        });
    }

    let becoming_unrecognised = match target_system_id {
        None => 0,
        Some(target) => {
            let held: Vec<String> = sqlx::query_scalar!(
                "SELECT classification FROM world_abilities WHERE world_id = $1",
                world_id
            )
            .fetch_all(&mut *conn)
            .await?;

            let vocabulary =
                crate::ability_vocabulary::for_system(systems_dir, Some(target), &held);
            held.iter()
                .filter(|classification| !vocabulary.recognises(classification))
                .count() as i32
        }
    };

    let actor_total: i64 = counts
        .iter()
        .filter(|entry| entry.kind == "actors")
        .map(|entry| i64::from(entry.count))
        .sum();

    let is_empty = actor_total == 0 && abilities == 0 && items == 0;
    let digest = digest_of(&counts, becoming_unrecognised);

    Ok(GraphQLContentInventory {
        counts,
        becoming_unrecognised,
        is_empty,
        digest,
    })
}

/// [`super::insert_world_sync`] through sqlx (spec 109): the world, its starter
/// scene, the scene made active and the system's hooks, in that order, on
/// the caller's transaction.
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
