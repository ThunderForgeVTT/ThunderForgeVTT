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

use diesel::prelude::*;
use serde_json::json;
use uuid::Uuid;

use crate::models::World;
use crate::notices;
use crate::schema::{
    scenes, users, world_actors, world_collection_members, world_collections, worlds,
};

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
pub fn rescue_characters_sync(
    conn: &mut PgConnection,
    departing: Uuid,
    doomed_worlds: &[Uuid],
) -> QueryResult<usize> {
    if doomed_worlds.is_empty() {
        return Ok(0);
    }

    let others: Vec<(Uuid, Uuid, Uuid)> = world_actors::table
        .filter(world_actors::world_id.eq_any(doomed_worlds))
        .filter(world_actors::owned_by.ne(departing))
        .order(world_actors::created_at.asc())
        .select((
            world_actors::world_id,
            world_actors::owned_by,
            world_actors::id,
        ))
        .load(conn)?;

    let mut by_world_and_player: BTreeMap<(Uuid, Uuid), Vec<Uuid>> = BTreeMap::new();
    for (world_id, player, actor_id) in others {
        by_world_and_player
            .entry((world_id, player))
            .or_default()
            .push(actor_id);
    }

    let mut moved = 0;
    for ((world_id, player), actors) in by_world_and_player {
        let source = source_of(conn, world_id)?;
        let destination = personal_world_sync(conn, player, &source)?;
        let ctx = crate::collections::copy::rescue_actors_sync(conn, destination, player, &actors)
            .map_err(|e| diesel::result::Error::QueryBuilderError(e.0.into()))?;
        // Spec 048: the character keeps the record of what was imported onto it.
        crate::sheet_import::account::keep_imports_of_rescued_sync(
            conn,
            player,
            destination,
            &ctx.actor_map,
            &ctx.ability_map,
            &ctx.item_map,
        )?;

        let collection_id = file_as_collection(conn, destination, player, &source.name, &ctx)?;
        let characters: Vec<&str> = ctx
            .created
            .iter()
            .filter(|record| record.member_type == "actor")
            .map(|record| record.name.as_str())
            .collect();
        notices::record_sync(
            conn,
            player,
            notices::kind::ACTOR_RESCUED,
            Some(json!({ "worldId": destination, "collectionId": collection_id })),
            Some(json!({
                "sourceWorldName": source.name,
                "destinationWorldId": destination,
                "collectionId": collection_id,
                "characters": characters,
            })),
        )?;
        moved += actors.len();
    }
    Ok(moved)
}

/// [`rescue_characters_sync`] through sqlx (spec 109): the same characters
/// moved to the same places, filed and told about in the same order, on the
/// caller's connection and inside its transaction.
///
/// A copy that fails is `sqlx::Error::Protocol` carrying the copy's message,
/// where the Diesel version wraps it as a `QueryBuilderError`.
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

/// [`personal_world_sync`] through sqlx (spec 109).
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

/// [`file_as_collection`] through sqlx (spec 109).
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

fn source_of(conn: &mut PgConnection, world_id: Uuid) -> QueryResult<Source> {
    let (name, game_system_id, interface_pack_id) = worlds::table
        .filter(worlds::id.eq(world_id))
        .select((
            worlds::name,
            worlds::game_system_id,
            worlds::interface_pack_id,
        ))
        .first::<(String, Option<String>, Option<String>)>(conn)?;
    Ok(Source {
        name,
        game_system_id,
        interface_pack_id,
    })
}

/// A world `player` owns on the source's game system and that has a scene to
/// put a character in — the oldest, so the answer is repeatable — or a new one.
fn personal_world_sync(
    conn: &mut PgConnection,
    player: Uuid,
    source: &Source,
) -> QueryResult<Uuid> {
    let existing = worlds::table
        .filter(worlds::created_by.eq(player))
        .filter(worlds::game_system_id.is_not_distinct_from(source.game_system_id.clone()))
        .filter(diesel::dsl::exists(
            scenes::table.filter(scenes::world_id.eq(worlds::id)),
        ))
        .order(worlds::created_at.asc())
        .select(worlds::id)
        .first::<Uuid>(conn)
        .optional()?;
    if let Some(world_id) = existing {
        return Ok(world_id);
    }

    let username: String = users::table
        .filter(users::id.eq(player))
        .select(users::username)
        .first(conn)?;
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
    crate::graphql::mutations_worlds::insert_world_sync(conn, &world, Uuid::now_v7(), now)?;
    Ok(world.id)
}

/// File everything rescued as one collection, named for the world it came from.
fn file_as_collection(
    conn: &mut PgConnection,
    destination: Uuid,
    player: Uuid,
    source_name: &str,
    ctx: &crate::collections::copy::CopyContext,
) -> QueryResult<Uuid> {
    let collection_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    diesel::insert_into(world_collections::table)
        .values((
            world_collections::id.eq(collection_id),
            world_collections::world_id.eq(destination),
            world_collections::name.eq(source_name.chars().take(200).collect::<String>()),
            world_collections::description.eq(Some(
                "Rescued when the world of this name was deleted with its creator's account.",
            )),
            world_collections::created_by.eq(player),
            world_collections::updated_by.eq(player),
            world_collections::created_at.eq(now),
            world_collections::updated_at.eq(now),
        ))
        .execute(conn)?;

    for (sort_order, record) in ctx.created.iter().enumerate() {
        diesel::insert_into(world_collection_members::table)
            .values((
                world_collection_members::id.eq(Uuid::now_v7()),
                world_collection_members::collection_id.eq(collection_id),
                world_collection_members::member_type.eq(&record.member_type),
                world_collection_members::member_id.eq(record.id),
                world_collection_members::sort_order.eq(sort_order as i32),
                world_collection_members::added_by.eq(player),
                world_collection_members::created_at.eq(now),
            ))
            .execute(conn)?;
    }
    Ok(collection_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{account_notices, world_actor_abilities, world_actor_inventory};
    use crate::test_support::{
        insert_test_ability, insert_test_actor, insert_test_item, insert_test_scene,
        insert_test_user, insert_test_world, test_app_state,
    };

    /// A departing GM's campaign with the GM's own actor and two players'
    /// characters, one knowing an ability and carrying an item. The second
    /// player already has a world with a scene; the first has none.
    struct Campaign {
        gm: Uuid,
        world: Uuid,
        homeless: Uuid,
        housed: Uuid,
        housed_home: Uuid,
    }

    fn campaign(conn: &mut PgConnection) -> Campaign {
        let gm = insert_test_user(conn);
        let world = insert_test_world(conn, gm);
        let scene = insert_test_scene(conn, world, gm);
        insert_test_actor(conn, world, scene, gm);

        let homeless = insert_test_user(conn);
        let aria = insert_test_actor(conn, world, scene, homeless);
        let ability = insert_test_ability(conn, world, gm);
        let item = insert_test_item(conn, world, gm);
        let now = chrono::Utc::now().naive_utc();
        diesel::insert_into(world_actor_abilities::table)
            .values((
                world_actor_abilities::id.eq(Uuid::now_v7()),
                world_actor_abilities::actor_id.eq(aria),
                world_actor_abilities::ability_id.eq(Some(ability)),
                world_actor_abilities::ability_name_snapshot.eq("Test Ability"),
                world_actor_abilities::created_at.eq(now),
                world_actor_abilities::updated_at.eq(now),
            ))
            .execute(conn)
            .expect("known ability");
        diesel::insert_into(world_actor_inventory::table)
            .values((
                world_actor_inventory::id.eq(Uuid::now_v7()),
                world_actor_inventory::actor_id.eq(aria),
                world_actor_inventory::item_id.eq(Some(item)),
                world_actor_inventory::item_name_snapshot.eq("Test Item"),
                world_actor_inventory::quantity.eq(2),
                world_actor_inventory::created_at.eq(now),
                world_actor_inventory::updated_at.eq(now),
            ))
            .execute(conn)
            .expect("carried item");

        let housed = insert_test_user(conn);
        let housed_home = insert_test_world(conn, housed);
        insert_test_scene(conn, housed_home, housed);
        insert_test_actor(conn, world, scene, housed);
        insert_test_actor(conn, world, scene, housed);

        Campaign {
            gm,
            world,
            homeless,
            housed,
            housed_home,
        }
    }

    /// Where one player's characters went, in terms both runs share.
    #[derive(Debug, PartialEq)]
    struct Landing {
        /// Whether the destination is the world they already had.
        own_world: bool,
        world_name_is_theirs: bool,
        actors: i64,
        abilities: i64,
        items: i64,
        known: i64,
        carried: Vec<(bool, i32)>,
        collection: (bool, Vec<String>),
        notices: Vec<String>,
    }

    fn landing(conn: &mut PgConnection, c: &Campaign, player: Uuid) -> Landing {
        use crate::schema::{world_abilities, world_items};

        let worlds_of: Vec<(Uuid, String)> = worlds::table
            .filter(worlds::created_by.eq(player))
            .order(worlds::created_at.asc())
            .select((worlds::id, worlds::name))
            .load(conn)
            .expect("worlds");
        assert_eq!(worlds_of.len(), 1, "one destination world");
        let (home, name) = worlds_of[0].clone();
        let actors: Vec<Uuid> = world_actors::table
            .filter(world_actors::world_id.eq(home))
            .select(world_actors::id)
            .load(conn)
            .expect("actors");
        let collection: (Uuid, String) = world_collections::table
            .filter(world_collections::world_id.eq(home))
            .select((world_collections::id, world_collections::name))
            .first(conn)
            .expect("collection");
        let campaign_name: String = worlds::table
            .find(c.world)
            .select(worlds::name)
            .first(conn)
            .expect("campaign");
        let mut members: Vec<String> = world_collection_members::table
            .filter(world_collection_members::collection_id.eq(collection.0))
            .order(world_collection_members::sort_order.asc())
            .select(world_collection_members::member_type)
            .load(conn)
            .expect("members");
        members.sort();
        Landing {
            own_world: home == c.housed_home,
            world_name_is_theirs: name.ends_with("'s characters"),
            actors: actors.len() as i64,
            abilities: world_abilities::table
                .filter(world_abilities::world_id.eq(home))
                .count()
                .get_result(conn)
                .expect("abilities"),
            items: world_items::table
                .filter(world_items::world_id.eq(home))
                .count()
                .get_result(conn)
                .expect("items"),
            known: world_actor_abilities::table
                .filter(world_actor_abilities::actor_id.eq_any(&actors))
                .filter(world_actor_abilities::ability_id.is_not_null())
                .count()
                .get_result(conn)
                .expect("known"),
            carried: world_actor_inventory::table
                .filter(world_actor_inventory::actor_id.eq_any(&actors))
                .select((
                    world_actor_inventory::item_id.is_not_null(),
                    world_actor_inventory::quantity,
                ))
                .load(conn)
                .expect("carried"),
            collection: (collection.1 == campaign_name, members),
            notices: account_notices::table
                .filter(account_notices::account_id.eq(player))
                .select(account_notices::kind)
                .load(conn)
                .expect("notices"),
        }
    }

    fn landings(conn: &mut PgConnection, c: &Campaign, moved: usize) -> (usize, Landing, Landing) {
        // The departing GM's own actor stayed behind, and got nothing.
        let gm_notices: i64 = account_notices::table
            .filter(account_notices::account_id.eq(c.gm))
            .count()
            .get_result(conn)
            .expect("gm notices");
        assert_eq!(gm_notices, 0);
        (
            moved,
            landing(conn, c, c.homeless),
            landing(conn, c, c.housed),
        )
    }

    /// Spec 109 T019: the sqlx twin moves, files and tells as
    /// `rescue_characters_sync` does.
    #[tokio::test]
    async fn the_sqlx_rescue_does_what_the_diesel_one_does() {
        let state = test_app_state();
        let mut conn = state.db_pool.get().expect("connection");

        let c = campaign(&mut conn);
        let moved = conn
            .transaction(|t| rescue_characters_sync(t, c.gm, &[c.world]))
            .expect("diesel");
        let by_diesel = landings(&mut conn, &c, moved);

        let c = campaign(&mut conn);
        let moved = {
            use sqlx::Connection as _;
            let mut pg = crate::db::acquire(&state.pg).await.expect("pg");
            let mut tx = pg.begin().await.expect("begin");
            let moved = rescue_characters(&mut tx, c.gm, &[c.world])
                .await
                .expect("sqlx");
            tx.commit().await.expect("commit");
            moved
        };
        let by_sqlx = landings(&mut conn, &c, moved);

        assert_eq!(by_diesel.0, 3);
        assert!(!by_diesel.1.own_world && by_diesel.1.world_name_is_theirs);
        assert!(by_diesel.2.own_world);
        assert_eq!(by_diesel.1.carried, vec![(true, 2)]);
        assert_eq!(by_sqlx, by_diesel);
    }

    /// Nothing doomed, nothing moved, on either side.
    #[tokio::test]
    async fn the_sqlx_rescue_of_no_worlds_moves_nothing() {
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
