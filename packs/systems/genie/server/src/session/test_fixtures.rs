//! Fixtures the session tests share: a Genie character, an item, and stock
//! of it in an actor's inventory.
//!
//! Spec 109: through sqlx, on the server's `TestDb`, so a test sets up with
//! the same `&mut conn` it uses for the server's own fixtures.

use thunderforge_server::compendium::origin::ContentOrigin;
use thunderforge_server::test_support::pg::TestDb;
use uuid::Uuid;

/// A player character in a Genie world, owned by `owner_id`.
pub(crate) fn insert_test_actor(
    db: &mut TestDb,
    world_id: Uuid,
    scene_id: Uuid,
    owner_id: Uuid,
) -> Uuid {
    db.run(move |c| {
        Box::pin(async move {
            let actor_id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type,
                     game_system_id, label, created_by, owned_by, is_public, is_npc,
                     created_at, updated_at, available_for_claim)
                 VALUES ($1, $2, $3, $4, 'character', 'genie', 'Test Actor', $5, $5, false,
                         false, $6, $6, false)",
                ContentOrigin::Authored as ContentOrigin,
                actor_id,
                world_id,
                scene_id,
                owner_id,
                now,
            )
            .execute(c)
            .await
            .expect("failed to insert test actor");
            actor_id
        })
    })
}

/// An item named `name` in `world_id`.
pub(crate) fn insert_test_item(
    db: &mut TestDb,
    world_id: Uuid,
    owner_id: Uuid,
    name: &str,
) -> Uuid {
    let name = name.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            let item_id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_items (origin, id, world_id, name, created_by, created_at,
                     updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $6)",
                ContentOrigin::Authored as ContentOrigin,
                item_id,
                world_id,
                name,
                owner_id,
                now,
            )
            .execute(c)
            .await
            .expect("failed to insert test item");
            item_id
        })
    })
}

/// `quantity` of `item_id` in `actor_id`'s inventory.
pub(crate) fn stock_item(
    db: &mut TestDb,
    actor_id: Uuid,
    item_id: Uuid,
    quantity: i32,
    owner_id: Uuid,
) {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_actor_inventory
                     (actor_id, item_id, item_name_snapshot, quantity, created_by, updated_by)
                 VALUES ($1, $2, 'Test Item', $3, $4, $4)",
                actor_id,
                item_id,
                quantity,
                owner_id,
            )
            .execute(c)
            .await
            .expect("failed to stock item");
        })
    })
}
