//! Spec 105 T047: the characters a reader holds, and the players' recap.

use super::*;
use crate::combat::fixtures::{FightTable, table};
use crate::test_support::test_app_state;

/// The combat fight table (area D's fixture, which has no sqlx twin yet:
/// TODO(109) switch to it when area D adds one). Set up on a Diesel
/// connection; everything the tests assert runs through sqlx.
fn fight_table(state: &AppState) -> FightTable {
    let mut conn = state.db_pool.get().expect("connection");
    table(&mut conn)
}

/// Gives `user` a player character called `label`, owned outright.
async fn own_character(conn: &mut PgConnection, t: &FightTable, user: Uuid, label: &str) -> Uuid {
    let id = Uuid::now_v7();
    let now = Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type, game_system_id,
             label, created_by, owned_by, is_public, is_npc, created_at, updated_at)
         VALUES ($1, $2, $3, $4, 'character', 'dnd5e', $5, $6, $6, false, false, $7, $7)",
        crate::compendium::origin::ContentOrigin::Authored
            as crate::compendium::origin::ContentOrigin,
        id,
        t.world_id,
        t.scene_id,
        label,
        user,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("insert character");
    id
}

async fn claim(conn: &mut PgConnection, t: &FightTable, user: Uuid, actor: Uuid) {
    let member: Uuid = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
        t.world_id,
        user,
    )
    .fetch_one(&mut *conn)
    .await
    .expect("member");
    sqlx::query!(
        "INSERT INTO world_actor_claims (id, actor_id, world_member_id, claimed_at)
         VALUES ($1, $2, $3, $4)",
        Uuid::now_v7(),
        actor,
        member,
        Utc::now(),
    )
    .execute(&mut *conn)
    .await
    .expect("claim");
}

async fn grant_owner(conn: &mut PgConnection, user: Uuid, actor: Uuid) {
    let now = Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_actor_permissions
             (id, actor_id, user_id, level, created_at, updated_at, granted_by_claim)
         VALUES ($1, $2, $3, 'Owner', $4, $4, false)",
        Uuid::now_v7(),
        actor,
        user,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("grant");
}

fn labels(rows: &[WorldActor]) -> Vec<&str> {
    rows.iter().map(|a| a.label.as_str()).collect()
}

#[tokio::test]
async fn the_claimed_character_comes_first_then_the_others_by_name() {
    let state = test_app_state();
    let t = fight_table(&state);
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let zed = own_character(&mut conn, &t, t.player, "Zed").await;
    own_character(&mut conn, &t, t.player, "Bram").await;
    own_character(&mut conn, &t, t.stranger, "Not Mine").await;
    grant_owner(&mut conn, t.player, t.aria_actor).await;
    // Owner of an NPC is not holding a character.
    grant_owner(&mut conn, t.player, t.goblin_actor).await;
    claim(&mut conn, &t, t.player, zed).await;

    let mine = my_characters(&mut conn, Viewer::caller(t.player, false), t.world_id)
        .await
        .expect("query");
    assert_eq!(labels(&mine), ["Zed", "Aria", "Bram"]);

    // The Game Master seeing the world as this player gets the same.
    let as_player = Viewer {
        user_id: t.player,
        is_admin: false,
        viewing_as: true,
        as_character: None,
    };
    assert_eq!(
        labels(
            &my_characters(&mut conn, as_player, t.world_id)
                .await
                .expect("query")
        ),
        ["Zed", "Aria", "Bram"]
    );

    // Someone outside the world holds nothing in it.
    let outsider =
        crate::test_support::pg::insert_test_user(&mut crate::test_support::pg::test_db());
    assert!(
        my_characters(&mut conn, Viewer::caller(outsider, false), t.world_id)
            .await
            .expect("query")
            .is_empty()
    );
}

#[tokio::test]
async fn only_the_game_master_writes_the_recap_and_an_empty_one_clears_it() {
    let state = test_app_state();
    let t = fight_table(&state);

    assert!(
        update_world_players_recap_impl(&state, t.player, false, t.world_id, "Hi".into())
            .await
            .is_err()
    );

    let world = update_world_players_recap_impl(
        &state,
        t.gm,
        false,
        t.world_id,
        "You reached [[Ravenhold]].".into(),
    )
    .await
    .expect("gm writes");
    assert_eq!(
        world.players_recap.as_deref(),
        Some("You reached [[Ravenhold]].")
    );
    assert!(world.players_recap_updated_at.is_some());
    // The Game Master's own notes are untouched.
    assert_eq!(world.session_notes, None);

    let cleared = update_world_players_recap_impl(&state, t.gm, false, t.world_id, "  ".into())
        .await
        .expect("gm clears");
    assert_eq!(cleared.players_recap, None);
    assert_eq!(cleared.players_recap_updated_at, None);
}
