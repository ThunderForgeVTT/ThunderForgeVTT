//! Spec 105 (R4, US4): a hidden lore entry reaches a player only once it is
//! shown to the party or to a character they hold, or granted outright; the
//! Game Master always sees it; nothing changes for an entry not hidden.
//!
//! The table is the fight fixture: a Game Master, a player who plays Aria,
//! and a stranger who is a member and holds nothing.

use super::*;
use crate::auth::viewer::Viewer;
use crate::combat::fixtures::{FightTable, table};
use crate::schema::world_reveals;
use crate::test_support::{insert_test_lore_entry, test_app_state};

fn hide(conn: &mut PgConnection, entry: Uuid) {
    diesel::update(world_lore_entries::table.filter(world_lore_entries::id.eq(entry)))
        .set(world_lore_entries::hidden.eq(true))
        .execute(conn)
        .expect("hide entry");
}

fn reveal(conn: &mut PgConnection, t: &FightTable, entry: Uuid, to: Option<Uuid>) -> Uuid {
    let id = Uuid::now_v7();
    diesel::insert_into(world_reveals::table)
        .values((
            world_reveals::id.eq(id),
            world_reveals::world_id.eq(t.world_id),
            world_reveals::target_kind.eq("lore_entry"),
            world_reveals::target_lore_entry_id.eq(entry),
            world_reveals::to_actor_id.eq(to),
            world_reveals::created_by.eq(t.gm),
        ))
        .execute(conn)
        .expect("reveal");
    id
}

fn sees(conn: &mut PgConnection, who: Uuid, entry: Uuid) -> bool {
    is_lore_visible_sync(conn, Viewer::caller(who, false), entry).expect("visibility")
}

fn listed(conn: &mut PgConnection, t: &FightTable, who: Uuid, entry: Uuid) -> bool {
    let rows: Vec<LoreEntry> = world_lore_entries::table
        .filter(world_lore_entries::world_id.eq(t.world_id))
        .select(LoreEntry::as_select())
        .load(conn)
        .expect("load");
    retain_visible_sync(
        conn,
        Viewer::caller(who, false),
        t.world_id,
        rows,
        |entry| LoreVisibility::from(entry),
    )
    .expect("retain")
    .iter()
    .any(|e| e.id == entry)
}

/// Both paths must agree, or a list and an address would tell different stories.
fn seen_both_ways(conn: &mut PgConnection, t: &FightTable, who: Uuid, entry: Uuid) -> bool {
    let by_id = sees(conn, who, entry);
    assert_eq!(
        by_id,
        listed(conn, t, who, entry),
        "list and address disagree"
    );
    by_id
}

#[tokio::test]
async fn an_entry_not_hidden_is_seen_by_every_member() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let entry = insert_test_lore_entry(&mut conn, t.world_id, t.gm);

    for who in [t.gm, t.player, t.stranger] {
        assert!(seen_both_ways(&mut conn, &t, who, entry));
    }
}

#[tokio::test]
async fn a_hidden_entry_is_the_game_masters_alone() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let entry = insert_test_lore_entry(&mut conn, t.world_id, t.gm);
    hide(&mut conn, entry);

    assert!(seen_both_ways(&mut conn, &t, t.gm, entry));
    assert!(!seen_both_ways(&mut conn, &t, t.player, entry));
    assert!(!seen_both_ways(&mut conn, &t, t.stranger, entry));
}

#[tokio::test]
async fn shown_to_the_party_it_reaches_every_member() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let entry = insert_test_lore_entry(&mut conn, t.world_id, t.gm);
    hide(&mut conn, entry);
    reveal(&mut conn, &t, entry, None);

    assert!(seen_both_ways(&mut conn, &t, t.player, entry));
    assert!(seen_both_ways(&mut conn, &t, t.stranger, entry));
}

#[tokio::test]
async fn a_secret_reaches_only_the_player_of_that_character() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let entry = insert_test_lore_entry(&mut conn, t.world_id, t.gm);
    hide(&mut conn, entry);
    reveal(&mut conn, &t, entry, Some(t.aria_actor));

    assert!(seen_both_ways(&mut conn, &t, t.player, entry));
    assert!(!seen_both_ways(&mut conn, &t, t.stranger, entry));
}

#[tokio::test]
async fn withdrawn_it_is_gone_again() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let entry = insert_test_lore_entry(&mut conn, t.world_id, t.gm);
    hide(&mut conn, entry);
    let shown = reveal(&mut conn, &t, entry, None);
    diesel::delete(world_reveals::table.filter(world_reveals::id.eq(shown)))
        .execute(&mut conn)
        .expect("withdraw");

    assert!(!seen_both_ways(&mut conn, &t, t.player, entry));
}

#[tokio::test]
async fn a_grant_on_one_hidden_entry_opens_that_entry() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let entry = insert_test_lore_entry(&mut conn, t.world_id, t.gm);
    let other = insert_test_lore_entry(&mut conn, t.world_id, t.gm);
    hide(&mut conn, entry);
    hide(&mut conn, other);
    diesel::insert_into(world_lore_permissions::table)
        .values((
            world_lore_permissions::id.eq(Uuid::now_v7()),
            world_lore_permissions::lore_entry_id.eq(entry),
            world_lore_permissions::world_member_user_id.eq(t.player),
            world_lore_permissions::level.eq("Viewer"),
        ))
        .execute(&mut conn)
        .expect("grant");

    assert!(seen_both_ways(&mut conn, &t, t.player, entry));
    assert!(!seen_both_ways(&mut conn, &t, t.player, other));
}

#[tokio::test]
async fn a_missing_entry_and_a_hidden_one_look_the_same() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let entry = insert_test_lore_entry(&mut conn, t.world_id, t.gm);
    hide(&mut conn, entry);

    let hidden = require_lore_visible(&state, Viewer::caller(t.player, false), entry)
        .await
        .expect_err("hidden");
    let missing = require_lore_visible(&state, Viewer::caller(t.player, false), Uuid::now_v7())
        .await
        .expect_err("missing");
    assert_eq!(hidden.message, missing.message);
}

#[tokio::test]
async fn a_hidden_npc_shown_to_the_party_is_seen_and_withdrawn_is_not() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let see = |conn: &mut PgConnection, who| {
        crate::auth::npc_visibility::is_actor_visible_sync(
            conn,
            Viewer::caller(who, false),
            t.goblin_actor,
        )
        .expect("visibility")
    };
    assert!(!see(&mut conn, t.player), "the goblin starts hidden");

    let id = Uuid::now_v7();
    diesel::insert_into(world_reveals::table)
        .values((
            world_reveals::id.eq(id),
            world_reveals::world_id.eq(t.world_id),
            world_reveals::target_kind.eq("actor"),
            world_reveals::target_actor_id.eq(t.goblin_actor),
            world_reveals::created_by.eq(t.gm),
        ))
        .execute(&mut conn)
        .expect("reveal goblin");
    assert!(see(&mut conn, t.player));
    assert!(see(&mut conn, t.stranger));

    diesel::delete(world_reveals::table.filter(world_reveals::id.eq(id)))
        .execute(&mut conn)
        .expect("withdraw");
    assert!(!see(&mut conn, t.player));
}

#[tokio::test]
async fn a_hidden_npc_shown_to_aria_is_seen_by_her_player_alone() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    diesel::insert_into(world_reveals::table)
        .values((
            world_reveals::id.eq(Uuid::now_v7()),
            world_reveals::world_id.eq(t.world_id),
            world_reveals::target_kind.eq("actor"),
            world_reveals::target_actor_id.eq(t.ogre_actor),
            world_reveals::to_actor_id.eq(t.aria_actor),
            world_reveals::created_by.eq(t.gm),
        ))
        .execute(&mut conn)
        .expect("reveal ogre to aria");

    let player = crate::auth::npc_visibility::is_actor_visible_sync(
        &mut conn,
        Viewer::caller(t.player, false),
        t.ogre_actor,
    );
    let stranger = crate::auth::npc_visibility::is_actor_visible_sync(
        &mut conn,
        Viewer::caller(t.stranger, false),
        t.ogre_actor,
    );
    assert!(player.expect("player"));
    assert!(!stranger.expect("stranger"));
}
