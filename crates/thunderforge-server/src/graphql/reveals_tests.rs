//! Spec 105 T055/T056: showing, keeping secrets, withdrawing.

use super::*;
use crate::auth::npc_visibility::held_in_world;
use crate::combat::fixtures::{FightTable, table};
use crate::test_support::{insert_test_lore_entry, insert_test_user, insert_test_world_member};

/// A second player with a character of their own, claimed.
fn second_player(conn: &mut PgConnection, t: &FightTable) -> (Uuid, Uuid) {
    use crate::schema::{world_actor_claims, world_members};
    let user = insert_test_user(conn);
    insert_test_world_member(conn, t.world_id, user, "Player");
    let actor = Uuid::now_v7();
    let now = Utc::now().naive_utc();
    diesel::insert_into(world_actors::table)
        .values((
            world_actors::origin.eq(crate::compendium::origin::ContentOrigin::Authored),
            world_actors::id.eq(actor),
            world_actors::world_id.eq(t.world_id),
            world_actors::scene_id.eq(t.scene_id),
            world_actors::actor_type.eq("character"),
            world_actors::game_system_id.eq("dnd5e"),
            world_actors::label.eq("Bram"),
            world_actors::created_by.eq(user),
            world_actors::owned_by.eq(user),
            world_actors::is_public.eq(false),
            world_actors::is_npc.eq(false),
            world_actors::created_at.eq(now),
            world_actors::updated_at.eq(now),
        ))
        .execute(conn)
        .expect("character");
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
    (user, actor)
}

fn labels(k: &Knowledge) -> (Vec<String>, Vec<String>) {
    (
        k.met.iter().map(|a| a.label.clone()).collect(),
        k.knows.iter().map(|e| e.title.clone()).collect(),
    )
}

#[test]
fn the_party_sees_what_it_was_shown_and_a_secret_stays_with_its_character() {
    let state = crate::test_support::test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let (_bram_player, bram) = second_player(&mut conn, &t);
    let pact = insert_test_lore_entry(&mut conn, t.world_id, t.gm);

    // The ogre to the party; the pact to Aria alone, twice (one reveal).
    let ogre = reveal_sync(
        &mut conn,
        t.world_id,
        t.gm,
        RevealTarget::Actor,
        t.ogre_actor,
        &[],
    )
    .expect("query")
    .expect("allowed");
    assert_eq!(ogre.len(), 1);
    assert_eq!(ogre[0].to_actor_id, None);
    for _ in 0..2 {
        reveal_sync(
            &mut conn,
            t.world_id,
            t.gm,
            RevealTarget::LoreEntry,
            pact,
            &[t.aria_actor],
        )
        .expect("query")
        .expect("allowed");
    }
    assert_eq!(
        reveals_of_sync(&mut conn, RevealTarget::LoreEntry, pact)
            .expect("query")
            .len(),
        1
    );

    let aria = knowledge_sync(&mut conn, t.world_id, t.aria_actor).expect("query");
    assert_eq!(
        labels(&aria),
        (vec![OGRE.to_string()], vec!["Test Lore Entry".to_string()])
    );
    assert_eq!(aria.secret_ids, vec![pact]);

    let bram_knows = knowledge_sync(&mut conn, t.world_id, bram).expect("query");
    assert_eq!(labels(&bram_knows), (vec![OGRE.to_string()], vec![]));
    assert!(bram_knows.secret_ids.is_empty());

    // Withdrawing the ogre takes it from everyone.
    diesel::delete(world_reveals::table.find(ogre[0].id))
        .execute(&mut conn)
        .expect("withdraw");
    let bram_after = knowledge_sync(&mut conn, t.world_id, bram).expect("query");
    assert!(bram_after.met.is_empty());
    // The player who holds Aria holds it for the reveal rules too.
    assert!(
        held_in_world(&mut conn, t.player, t.world_id)
            .expect("query")
            .contains(&t.aria_actor)
    );
}

const OGRE: &str = crate::combat::fixtures::OGRE_NAME;

#[test]
fn a_reveal_is_refused_for_what_is_not_in_the_world_or_not_an_npc() {
    let state = crate::test_support::test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let elsewhere = table(&mut conn);

    let refuse = |conn: &mut PgConnection, target, id, to: &[Uuid]| {
        reveal_sync(conn, t.world_id, t.gm, target, id, to)
            .expect("query")
            .expect_err("refused")
    };
    assert_eq!(
        refuse(&mut conn, RevealTarget::Actor, elsewhere.ogre_actor, &[]),
        RevealRefusal::NoSuchTarget
    );
    assert_eq!(
        refuse(&mut conn, RevealTarget::Actor, t.aria_actor, &[]),
        RevealRefusal::NotAnNpc
    );
    // Shown "to" an NPC, or to a character of another world: no.
    assert_eq!(
        refuse(
            &mut conn,
            RevealTarget::Actor,
            t.ogre_actor,
            &[t.goblin_actor]
        ),
        RevealRefusal::NoSuchCharacter
    );
    assert_eq!(
        refuse(
            &mut conn,
            RevealTarget::Actor,
            t.ogre_actor,
            &[elsewhere.aria_actor]
        ),
        RevealRefusal::NoSuchCharacter
    );
}
