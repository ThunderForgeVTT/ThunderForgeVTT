//! Spec 105 (R4, US4): a hidden lore entry reaches a player only once it is
//! shown to the party or to a character they hold, or granted outright; the
//! Game Master always sees it; nothing changes for an entry not hidden.
//!
//! The table is the fight fixture: a Game Master, a player who plays Aria,
//! and a stranger who is a member and holds nothing.

use super::*;
use crate::auth::viewer::Viewer;
use crate::combat::fixtures::{FightTable, table};
use crate::test_support::pg::{insert_test_lore_entry, test_db};
use crate::test_support::{test_app_state, try_test_connection};

/// The fight table. `combat::fixtures::table` is the combat area's, on a
/// Diesel connection.
fn fight_table() -> FightTable {
    table(&mut try_test_connection().expect("connection"))
}

async fn hide(conn: &mut sqlx::PgConnection, entry: Uuid) {
    sqlx::query!(
        "UPDATE world_lore_entries SET hidden = true WHERE id = $1",
        entry
    )
    .execute(&mut *conn)
    .await
    .expect("hide entry");
}

async fn reveal(
    conn: &mut sqlx::PgConnection,
    t: &FightTable,
    entry: Uuid,
    to: Option<Uuid>,
) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_reveals
             (id, world_id, target_kind, target_lore_entry_id, to_actor_id, created_by)
         VALUES ($1, $2, 'lore_entry', $3, $4, $5)",
        id,
        t.world_id,
        entry,
        to,
        t.gm,
    )
    .execute(&mut *conn)
    .await
    .expect("reveal");
    id
}

async fn withdraw(conn: &mut sqlx::PgConnection, reveal: Uuid) {
    sqlx::query!("DELETE FROM world_reveals WHERE id = $1", reveal)
        .execute(&mut *conn)
        .await
        .expect("withdraw");
}

async fn sees(conn: &mut sqlx::PgConnection, who: Uuid, entry: Uuid) -> bool {
    is_lore_visible_pg(conn, Viewer::caller(who, false), entry)
        .await
        .expect("visibility")
}

async fn listed(conn: &mut sqlx::PgConnection, t: &FightTable, who: Uuid, entry: Uuid) -> bool {
    let rows = sqlx::query!(
        "SELECT id, hidden FROM world_lore_entries WHERE world_id = $1",
        t.world_id
    )
    .fetch_all(&mut *conn)
    .await
    .expect("load");
    retain_visible_pg(conn, Viewer::caller(who, false), t.world_id, rows, |row| {
        LoreVisibility {
            id: row.id,
            hidden: row.hidden,
        }
    })
    .await
    .expect("retain")
    .iter()
    .any(|e| e.id == entry)
}

/// Both paths must agree, or a list and an address would tell different stories.
async fn seen_both_ways(
    conn: &mut sqlx::PgConnection,
    t: &FightTable,
    who: Uuid,
    entry: Uuid,
) -> bool {
    let by_id = sees(conn, who, entry).await;
    assert_eq!(
        by_id,
        listed(conn, t, who, entry).await,
        "list and address disagree"
    );
    by_id
}

#[tokio::test]
async fn an_entry_not_hidden_is_seen_by_every_member() {
    let state = test_app_state();
    let t = fight_table();
    let entry = insert_test_lore_entry(&mut test_db(), t.world_id, t.gm);
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");

    for who in [t.gm, t.player, t.stranger] {
        assert!(seen_both_ways(&mut conn, &t, who, entry).await);
    }
}

#[tokio::test]
async fn a_hidden_entry_is_the_game_masters_alone() {
    let state = test_app_state();
    let t = fight_table();
    let entry = insert_test_lore_entry(&mut test_db(), t.world_id, t.gm);
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    hide(&mut conn, entry).await;

    assert!(seen_both_ways(&mut conn, &t, t.gm, entry).await);
    assert!(!seen_both_ways(&mut conn, &t, t.player, entry).await);
    assert!(!seen_both_ways(&mut conn, &t, t.stranger, entry).await);
}

#[tokio::test]
async fn shown_to_the_party_it_reaches_every_member() {
    let state = test_app_state();
    let t = fight_table();
    let entry = insert_test_lore_entry(&mut test_db(), t.world_id, t.gm);
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    hide(&mut conn, entry).await;
    reveal(&mut conn, &t, entry, None).await;

    assert!(seen_both_ways(&mut conn, &t, t.player, entry).await);
    assert!(seen_both_ways(&mut conn, &t, t.stranger, entry).await);
}

#[tokio::test]
async fn a_secret_reaches_only_the_player_of_that_character() {
    let state = test_app_state();
    let t = fight_table();
    let entry = insert_test_lore_entry(&mut test_db(), t.world_id, t.gm);
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    hide(&mut conn, entry).await;
    reveal(&mut conn, &t, entry, Some(t.aria_actor)).await;

    assert!(seen_both_ways(&mut conn, &t, t.player, entry).await);
    assert!(!seen_both_ways(&mut conn, &t, t.stranger, entry).await);
}

#[tokio::test]
async fn withdrawn_it_is_gone_again() {
    let state = test_app_state();
    let t = fight_table();
    let entry = insert_test_lore_entry(&mut test_db(), t.world_id, t.gm);
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    hide(&mut conn, entry).await;
    let shown = reveal(&mut conn, &t, entry, None).await;
    withdraw(&mut conn, shown).await;

    assert!(!seen_both_ways(&mut conn, &t, t.player, entry).await);
}

#[tokio::test]
async fn a_grant_on_one_hidden_entry_opens_that_entry() {
    let state = test_app_state();
    let t = fight_table();
    let mut db = test_db();
    let entry = insert_test_lore_entry(&mut db, t.world_id, t.gm);
    let other = insert_test_lore_entry(&mut db, t.world_id, t.gm);
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    hide(&mut conn, entry).await;
    hide(&mut conn, other).await;
    sqlx::query!(
        "INSERT INTO world_lore_permissions (id, lore_entry_id, world_member_user_id, level)
         VALUES ($1, $2, $3, 'Viewer')",
        Uuid::now_v7(),
        entry,
        t.player,
    )
    .execute(&mut *conn)
    .await
    .expect("grant");

    assert!(seen_both_ways(&mut conn, &t, t.player, entry).await);
    assert!(!seen_both_ways(&mut conn, &t, t.player, other).await);
}

#[tokio::test]
async fn a_missing_entry_and_a_hidden_one_look_the_same() {
    let state = test_app_state();
    let t = fight_table();
    let entry = insert_test_lore_entry(&mut test_db(), t.world_id, t.gm);
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    hide(&mut conn, entry).await;

    let hidden = require_lore_visible(&state, Viewer::caller(t.player, false), entry)
        .await
        .expect_err("hidden");
    let missing = require_lore_visible(&state, Viewer::caller(t.player, false), Uuid::now_v7())
        .await
        .expect_err("missing");
    assert_eq!(hidden.message, missing.message);
}

async fn sees_actor(conn: &mut sqlx::PgConnection, who: Uuid, actor: Uuid) -> bool {
    crate::auth::npc_visibility::is_actor_visible_sync_pg(conn, Viewer::caller(who, false), actor)
        .await
        .expect("visibility")
}

#[tokio::test]
async fn a_hidden_npc_shown_to_the_party_is_seen_and_withdrawn_is_not() {
    let state = test_app_state();
    let t = fight_table();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    assert!(
        !sees_actor(&mut conn, t.player, t.goblin_actor).await,
        "the goblin starts hidden"
    );

    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_reveals (id, world_id, target_kind, target_actor_id, created_by)
         VALUES ($1, $2, 'actor', $3, $4)",
        id,
        t.world_id,
        t.goblin_actor,
        t.gm,
    )
    .execute(&mut *conn)
    .await
    .expect("reveal goblin");
    assert!(sees_actor(&mut conn, t.player, t.goblin_actor).await);
    assert!(sees_actor(&mut conn, t.stranger, t.goblin_actor).await);

    withdraw(&mut conn, id).await;
    assert!(!sees_actor(&mut conn, t.player, t.goblin_actor).await);
}

#[tokio::test]
async fn a_hidden_npc_shown_to_aria_is_seen_by_her_player_alone() {
    let state = test_app_state();
    let t = fight_table();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    sqlx::query!(
        "INSERT INTO world_reveals
             (id, world_id, target_kind, target_actor_id, to_actor_id, created_by)
         VALUES ($1, $2, 'actor', $3, $4, $5)",
        Uuid::now_v7(),
        t.world_id,
        t.ogre_actor,
        t.aria_actor,
        t.gm,
    )
    .execute(&mut *conn)
    .await
    .expect("reveal ogre to aria");

    assert!(sees_actor(&mut conn, t.player, t.ogre_actor).await);
    assert!(!sees_actor(&mut conn, t.stranger, t.ogre_actor).await);
}
