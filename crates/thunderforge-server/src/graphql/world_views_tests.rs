//! Spec 105 T047: the characters a reader holds, and the players' recap.

use super::*;
use crate::combat::fixtures::{FightTable, table};
use crate::test_support::test_app_state;

/// Gives `user` a player character called `label`, owned outright.
fn own_character(conn: &mut PgConnection, t: &FightTable, user: Uuid, label: &str) -> Uuid {
    let id = Uuid::now_v7();
    let now = Utc::now().naive_utc();
    diesel::insert_into(world_actors::table)
        .values((
            world_actors::origin.eq(crate::compendium::origin::ContentOrigin::Authored),
            world_actors::id.eq(id),
            world_actors::world_id.eq(t.world_id),
            world_actors::scene_id.eq(t.scene_id),
            world_actors::actor_type.eq("character"),
            world_actors::game_system_id.eq("dnd5e"),
            world_actors::label.eq(label),
            world_actors::created_by.eq(user),
            world_actors::owned_by.eq(user),
            world_actors::is_public.eq(false),
            world_actors::is_npc.eq(false),
            world_actors::created_at.eq(now),
            world_actors::updated_at.eq(now),
        ))
        .execute(conn)
        .expect("insert character");
    id
}

fn claim(conn: &mut PgConnection, t: &FightTable, user: Uuid, actor: Uuid) {
    let member: Uuid = world_members::table
        .filter(world_members::world_id.eq(t.world_id))
        .filter(world_members::user_id.eq(user))
        .select(world_members::id)
        .first(conn)
        .expect("member");
    diesel::insert_into(world_actor_claims::table)
        .values((
            world_actor_claims::id.eq(Uuid::now_v7()),
            world_actor_claims::actor_id.eq(actor),
            world_actor_claims::world_member_id.eq(member),
            world_actor_claims::claimed_at.eq(Utc::now()),
        ))
        .execute(conn)
        .expect("claim");
}

fn grant_owner(conn: &mut PgConnection, user: Uuid, actor: Uuid) {
    let now = Utc::now().naive_utc();
    diesel::insert_into(world_actor_permissions::table)
        .values((
            world_actor_permissions::id.eq(Uuid::now_v7()),
            world_actor_permissions::actor_id.eq(actor),
            world_actor_permissions::user_id.eq(user),
            world_actor_permissions::level.eq("Owner"),
            world_actor_permissions::created_at.eq(now),
            world_actor_permissions::updated_at.eq(now),
            world_actor_permissions::granted_by_claim.eq(false),
        ))
        .execute(conn)
        .expect("grant");
}

fn labels(rows: &[WorldActor]) -> Vec<&str> {
    rows.iter().map(|a| a.label.as_str()).collect()
}

#[test]
fn the_claimed_character_comes_first_then_the_others_by_name() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let zed = own_character(&mut conn, &t, t.player, "Zed");
    own_character(&mut conn, &t, t.player, "Bram");
    own_character(&mut conn, &t, t.stranger, "Not Mine");
    grant_owner(&mut conn, t.player, t.aria_actor);
    // Owner of an NPC is not holding a character.
    grant_owner(&mut conn, t.player, t.goblin_actor);
    claim(&mut conn, &t, t.player, zed);

    let mine =
        my_characters_sync(&mut conn, Viewer::caller(t.player, false), t.world_id).expect("query");
    assert_eq!(labels(&mine), ["Zed", "Aria", "Bram"]);

    // The Game Master seeing the world as this player gets the same.
    let as_player = Viewer {
        user_id: t.player,
        is_admin: false,
        viewing_as: true,
        as_character: None,
    };
    assert_eq!(
        labels(&my_characters_sync(&mut conn, as_player, t.world_id).expect("query")),
        ["Zed", "Aria", "Bram"]
    );

    // Someone outside the world holds nothing in it.
    let outsider = crate::test_support::insert_test_user(&mut conn);
    assert!(
        my_characters_sync(&mut conn, Viewer::caller(outsider, false), t.world_id)
            .expect("query")
            .is_empty()
    );
}

#[tokio::test]
async fn only_the_game_master_writes_the_recap_and_an_empty_one_clears_it() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    drop(conn);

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
