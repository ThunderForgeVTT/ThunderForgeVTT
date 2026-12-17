//! Spec 113 (T009, T014): lore changes are announced, ids only, and reach
//! only who may see them.

use super::*;
use crate::graphql::mutations_lore::{
    CreateLoreEntryInput, UpdateLoreEntryInput, create_lore_entry_impl, delete_lore_entry_impl,
    update_lore_entry_impl,
};
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

#[test]
fn payloads_hold_ids_and_the_flag_only() {
    let a = Uuid::now_v7();
    let b = Uuid::now_v7();
    let entry = LoreChange::Entry {
        id: a,
        gm_only: true,
    }
    .payload();
    let keys: Vec<&String> = entry.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 3, "{entry}");
    assert_eq!(entry["scope"], "entry");
    assert_eq!(entry["loreEntryId"], a.to_string());
    let rel = LoreChange::Relationship {
        ids: [a, b],
        gm_only: false,
    }
    .payload();
    assert_eq!(rel["loreEntryIds"][1], b.to_string());
    assert!(!is_gm_only(Some(&rel)));
    let world = LoreChange::World { gm_only: true }.payload();
    assert!(is_gm_only(Some(&world)));
    assert!(is_gm_only(None), "an unreadable payload is withheld");
}

async fn lore_events_since(
    state: &AppState,
    world: Uuid,
    after: i64,
) -> Vec<(i64, serde_json::Value)> {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    sqlx::query!(
        r#"SELECT id, token_event AS "token_event: serde_json::Value" FROM world_events
           WHERE world_id = $1 AND event_code = $2 AND id > $3 ORDER BY id"#,
        world,
        EVENT_CODE_LORE_CHANGED,
        after,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.id, r.token_event.unwrap_or_default()))
    .collect()
}

#[tokio::test]
async fn a_persons_save_is_announced_and_reaches_only_who_may_see_it() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let player = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world, gm, "Owner");
    insert_test_world_member(&mut db, world, player, "Player");

    let open = create_lore_entry_impl(
        &state,
        gm,
        false,
        CreateLoreEntryInput {
            world_id: world,
            title: "The Cracked Cauldron".into(),
            content: Some("A crooked tavern.".into()),
            hidden: None,
        },
    )
    .await
    .unwrap();
    let before = lore_events_since(&state, world, 0).await;
    assert_eq!(before.len(), 1, "create announces once: {before:?}");
    let cursor = before[0].0;

    update_lore_entry_impl(
        &state,
        gm,
        false,
        UpdateLoreEntryInput {
            lore_entry_id: open.id,
            title: None,
            content: Some("A crooked tavern, and a cellar.".into()),
            expected_current_revision_id: open.current_revision_id,
        },
    )
    .await
    .unwrap();
    let after = lore_events_since(&state, world, cursor).await;
    assert_eq!(after.len(), 1, "{after:?}");
    let payload = &after[0].1;
    assert_eq!(payload["loreEntryId"], open.id.to_string());
    assert_eq!(payload["gmOnly"], false);
    assert!(
        !payload.to_string().contains("Cauldron"),
        "no words in a payload: {payload}"
    );

    let hidden = create_lore_entry_impl(
        &state,
        gm,
        false,
        CreateLoreEntryInput {
            world_id: world,
            title: "The Sealed Vault".into(),
            content: Some("Behind the door.".into()),
            hidden: Some(true),
        },
    )
    .await
    .unwrap();
    let events = lore_events_since(&state, world, after[0].0).await;
    let payload = &events.last().unwrap().1;
    assert_eq!(payload["gmOnly"], true);

    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    assert!(!reaches_player(&mut conn, player, false, Some(payload)).await);
    // Shown to the player: now it reaches them.
    sqlx::query!(
        "INSERT INTO world_lore_permissions (id, lore_entry_id, world_member_user_id, level)
         VALUES ($1, $2, $3, 'Viewer')",
        Uuid::now_v7(),
        hidden.id,
        player,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    assert!(reaches_player(&mut conn, player, false, Some(payload)).await);
    sqlx::query!(
        "DELETE FROM world_lore_permissions WHERE lore_entry_id = $1",
        hidden.id
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);

    // A deleted hidden entry: GM-only, and gone, so no player check passes.
    let cursor = events.last().unwrap().0;
    assert!(
        delete_lore_entry_impl(&state, gm, false, hidden.id)
            .await
            .unwrap()
    );
    let deleted = lore_events_since(&state, world, cursor).await;
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].1["gmOnly"], true);
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    assert!(!reaches_player(&mut conn, player, false, Some(&deleted[0].1)).await);
}
