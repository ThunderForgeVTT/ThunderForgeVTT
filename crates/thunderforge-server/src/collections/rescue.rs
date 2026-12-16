//! A player's character outlives the world it was played in.
//!
//! Decided 2026-09-08, and applied by spec 039 to both ways an account ends —
//! a person deleting their own, and a termination window closing: **the
//! account's worlds are deleted, including ones other people play in, but
//! every character owned by somebody else is moved to that somebody first.**
//! A character is its player's work, not the world owner's.
//!
//! # Where it goes
//!
//! Into a world the player owns **on the same game system** — a character sheet
//! written for one system is not a character in another — or, if they have
//! none, a new "<name>'s characters" world on that system. Inside it, the
//! rescued characters (and their own abilities and items, so they arrive
//! whole) are filed as a **collection named for the world they came from**.
//!
//! The collection is not decoration. Content is expected to move out onto a
//! person's profile one day, organised by collection; a rescued character is
//! then already filed where that move will look for it.

use std::collections::BTreeMap;

use serde_json::json;
use uuid::Uuid;

use crate::models::World;
use crate::notices;

/// What the world a character came from was.
struct Source {
    name: String,
    game_system_id: Option<String>,
    interface_pack_id: Option<String>,
}

/// Move every character in `doomed_worlds` that belongs to somebody other than
/// `departing` to its player, before those worlds are deleted. Returns how many
/// characters were moved.
///
/// On the caller's connection and inside its transaction: a deletion whose
/// rescue failed rolls back whole, rather than deleting a world whose
/// characters were never moved.
///
/// A copy that fails is `sqlx::Error::Protocol` carrying the copy's message.
pub async fn rescue_characters(
    conn: &mut sqlx::PgConnection,
    departing: Uuid,
    doomed_worlds: &[Uuid],
) -> Result<usize, sqlx::Error> {
    if doomed_worlds.is_empty() {
        return Ok(0);
    }

    let others = sqlx::query!(
        "SELECT world_id, owned_by, id FROM world_actors
         WHERE world_id = ANY($1) AND owned_by <> $2
         ORDER BY created_at ASC",
        doomed_worlds,
        departing,
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut by_world_and_player: BTreeMap<(Uuid, Uuid), Vec<Uuid>> = BTreeMap::new();
    for row in others {
        by_world_and_player
            .entry((row.world_id, row.owned_by))
            .or_default()
            .push(row.id);
    }

    let mut moved = 0;
    for ((world_id, player), actors) in by_world_and_player {
        let source = source_of_pg(&mut *conn, world_id).await?;
        let destination = personal_world(&mut *conn, player, &source).await?;
        let ctx = crate::collections::copy::rescue_actors(&mut *conn, destination, player, &actors)
            .await
            .map_err(|e| sqlx::Error::Protocol(e.0))?;
        // Spec 048: the character keeps the record of what was imported onto it.
        crate::sheet_import::account::keep_imports_of_rescued(
            &mut *conn,
            player,
            destination,
            &ctx.actor_map,
            &ctx.ability_map,
            &ctx.item_map,
        )
        .await?;

        let collection_id =
            file_as_collection_pg(&mut *conn, destination, player, &source.name, &ctx).await?;
        let characters: Vec<&str> = ctx
            .created
            .iter()
            .filter(|record| record.member_type == "actor")
            .map(|record| record.name.as_str())
            .collect();
        notices::record(
            &mut *conn,
            player,
            notices::kind::ACTOR_RESCUED,
            Some(json!({ "worldId": destination, "collectionId": collection_id })),
            Some(json!({
                "sourceWorldName": source.name,
                "destinationWorldId": destination,
                "collectionId": collection_id,
                "characters": characters,
            })),
        )
        .await?;
        moved += actors.len();
    }
    Ok(moved)
}

async fn source_of_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<Source, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT name, game_system_id, interface_pack_id FROM worlds WHERE id = $1",
        world_id,
    )
    .fetch_one(conn)
    .await?;
    Ok(Source {
        name: row.name,
        game_system_id: row.game_system_id,
        interface_pack_id: row.interface_pack_id,
    })
}

/// A world `player` owns on the source's game system and that has a scene to
/// put a character in — the oldest, so the answer is repeatable — or a new one.
async fn personal_world(
    conn: &mut sqlx::PgConnection,
    player: Uuid,
    source: &Source,
) -> Result<Uuid, sqlx::Error> {
    let existing = sqlx::query_scalar!(
        "SELECT w.id FROM worlds AS w
         WHERE w.created_by = $1
           AND w.game_system_id IS NOT DISTINCT FROM $2
           AND EXISTS (SELECT 1 FROM scenes AS s WHERE s.world_id = w.id)
         ORDER BY w.created_at ASC
         LIMIT 1",
        player,
        source.game_system_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(world_id) = existing {
        return Ok(world_id);
    }

    let username = sqlx::query_scalar!("SELECT username FROM users WHERE id = $1", player)
        .fetch_one(&mut *conn)
        .await?;
    let now = chrono::Utc::now().naive_utc();
    let world = World {
        id: Uuid::now_v7(),
        name: format!("{username}'s characters"),
        description: Some(
            "Characters moved here when the worlds they were played in were deleted.".to_string(),
        ),
        game_system_id: source.game_system_id.clone(),
        interface_pack_id: source.interface_pack_id.clone(),
        created_by: player,
        updated_by: player,
        created_at: now,
        updated_at: now,
        session_notes: None,
        allow_player_created_actors: false,
        genie_resource_carryover_enabled: false,
        default_scene_grid_type: "square".to_string(),
        active_scene_id: None,
        auto_apply_npc_damage: false,
        // Spec 044 FR-030a: on, as the migration backfilled every old world.
        allow_player_actor_art: true,
        rolls_cleared_at: None,
        players_recap: None,
        players_recap_updated_at: None,
        link_previews: false,
    };
    crate::graphql::mutations_worlds::insert_world(conn, &world, Uuid::now_v7(), now).await?;
    Ok(world.id)
}

/// File everything rescued as one collection, named for the world it came from.
async fn file_as_collection_pg(
    conn: &mut sqlx::PgConnection,
    destination: Uuid,
    player: Uuid,
    source_name: &str,
    ctx: &crate::collections::copy::CopyContext,
) -> Result<Uuid, sqlx::Error> {
    let collection_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_collections (id, world_id, name, description, created_by,
             updated_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5, $6, $6)",
        collection_id,
        destination,
        source_name.chars().take(200).collect::<String>(),
        "Rescued when the world of this name was deleted with its creator's account.",
        player,
        now,
    )
    .execute(&mut *conn)
    .await?;

    for (sort_order, record) in ctx.created.iter().enumerate() {
        sqlx::query!(
            "INSERT INTO world_collection_members (id, collection_id, member_type, member_id,
                 sort_order, added_by, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            Uuid::now_v7(),
            collection_id,
            record.member_type,
            record.id,
            sort_order as i32,
            player,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(collection_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_app_state;

    /// Nothing doomed, nothing moved.
    #[tokio::test]
    async fn a_rescue_of_no_worlds_moves_nothing() {
        let state = test_app_state();
        let mut pg = crate::db::acquire(&state.pg).await.expect("pg");
        assert_eq!(
            rescue_characters(&mut pg, Uuid::now_v7(), &[])
                .await
                .expect("sqlx"),
            0
        );
    }
}
