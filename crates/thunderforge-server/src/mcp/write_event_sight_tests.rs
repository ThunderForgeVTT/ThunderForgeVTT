//! Spec 107: an assistant-write event reaches a player only for what the
//! player may read.

use serde_json::json;
use uuid::Uuid;

use super::reaches_player;
use crate::test_support::pg::{
    insert_test_ability, insert_test_item, insert_test_lore_entry, insert_test_user,
    insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

fn payload(kind: &str, id: Uuid) -> serde_json::Value {
    json!({ "kind": kind, "contentId": id, "client": "Claude" })
}

#[tokio::test]
async fn a_player_hears_of_what_they_may_read_and_of_nothing_hidden() {
    let state = test_app_state();
    let mut conn = test_db();
    let gm = insert_test_user(&mut conn);
    let player = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    insert_test_world_member(&mut conn, world, player, "Player");

    let open_lore = insert_test_lore_entry(&mut conn, world, gm);
    let draft = insert_test_lore_entry(&mut conn, world, gm);
    sqlx::query!(
        "UPDATE world_lore_entries SET hidden = true WHERE id = $1",
        draft
    )
    .execute(&state.pg)
    .await
    .unwrap();
    let open_ability = insert_test_ability(&mut conn, world, gm);
    let secret_ability = insert_test_ability(&mut conn, world, gm);
    sqlx::query!(
        "UPDATE world_abilities SET gm_only = true WHERE id = $1",
        secret_ability
    )
    .execute(&state.pg)
    .await
    .unwrap();
    let item = insert_test_item(&mut conn, world, gm);
    // An objective is secret until revealed (spec 106).
    let objective = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_objectives (id, world_id, title, body, status, tags, position, created_by, updated_by)
         VALUES ($1, $2, 'The bell', '', 'active', '{}', 0, $3, $3)",
        objective,
        world,
        gm,
    )
    .execute(&state.pg)
    .await
    .unwrap();

    let reaches = |kind: &'static str, id: Uuid| {
        let state = state.clone();
        async move { reaches_player(&state, player, false, world, Some(&payload(kind, id))).await }
    };
    assert!(reaches("lore_entry", open_lore).await, "open lore");
    assert!(!reaches("lore_entry", draft).await, "a hidden draft");
    assert!(reaches("ability", open_ability).await, "an open ability");
    assert!(
        !reaches("ability", secret_ability).await,
        "a GM-only ability"
    );
    assert!(reaches("item", item).await, "an item");
    assert!(
        !reaches("objective", objective).await,
        "an unrevealed objective"
    );
    assert!(
        !reaches("lore_entry", Uuid::new_v4()).await,
        "nothing at all"
    );
    assert!(
        !reaches_player(&state, player, false, world, None).await,
        "no payload"
    );
    let stranger = insert_test_user(&mut conn);
    assert!(
        !reaches_player(
            &state,
            stranger,
            false,
            world,
            Some(&payload("lore_entry", open_lore))
        )
        .await,
        "a stranger"
    );
}
