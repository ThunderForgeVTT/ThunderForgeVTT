//! Spec 105 T055/T056: showing, keeping secrets, withdrawing.

use super::*;
use crate::auth::npc_visibility::held_in_world_pg;
use crate::combat::fixtures::{FightTable, table};
use crate::test_support::pg::{insert_test_lore_entry, insert_test_user, insert_test_world_member};
use crate::test_support::{test_app_state, try_test_connection};

/// A second player with a character of their own, claimed.
async fn second_player(conn: &mut sqlx::PgConnection, t: &FightTable) -> (Uuid, Uuid) {
    let mut db = crate::test_support::pg::test_db();
    let user = insert_test_user(&mut db);
    insert_test_world_member(&mut db, t.world_id, user, "Player");
    let actor = Uuid::now_v7();
    let now = Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type, game_system_id,
             label, created_by, owned_by, is_public, is_npc, created_at, updated_at)
         VALUES ($1, $2, $3, $4, 'character', 'dnd5e', 'Bram', $5, $5, false, false, $6, $6)",
        crate::compendium::origin::ContentOrigin::Authored as _,
        actor,
        t.world_id,
        t.scene_id,
        user,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("character");
    let member = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
        t.world_id,
        user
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
    (user, actor)
}

fn labels(k: &Knowledge) -> (Vec<String>, Vec<String>) {
    (
        k.met.iter().map(|a| a.label.clone()).collect(),
        k.knows.iter().map(|e| e.title.clone()).collect(),
    )
}

#[tokio::test]
async fn the_party_sees_what_it_was_shown_and_a_secret_stays_with_its_character() {
    let state = test_app_state();
    // `combat::fixtures::table` is the combat area's, on a Diesel connection.
    let t = table(&mut try_test_connection().expect("connection"));
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let (_bram_player, bram) = second_player(&mut conn, &t).await;
    let pact = insert_test_lore_entry(&mut crate::test_support::pg::test_db(), t.world_id, t.gm);

    // The ogre to the party; the pact to Aria alone, twice (one reveal).
    let ogre = reveal(
        &mut conn,
        t.world_id,
        t.gm,
        RevealTarget::Actor,
        t.ogre_actor,
        &[],
    )
    .await
    .expect("query")
    .expect("allowed");
    assert_eq!(ogre.len(), 1);
    assert_eq!(ogre[0].to_actor_id, None);
    for _ in 0..2 {
        reveal(
            &mut conn,
            t.world_id,
            t.gm,
            RevealTarget::LoreEntry,
            pact,
            &[t.aria_actor],
        )
        .await
        .expect("query")
        .expect("allowed");
    }
    assert_eq!(
        reveals_of(&mut conn, RevealTarget::LoreEntry, pact)
            .await
            .expect("query")
            .len(),
        1
    );

    let aria = knowledge(&mut conn, t.world_id, t.aria_actor)
        .await
        .expect("query");
    assert_eq!(
        labels(&aria),
        (vec![OGRE.to_string()], vec!["Test Lore Entry".to_string()])
    );
    assert_eq!(aria.secret_ids, vec![pact]);

    let bram_knows = knowledge(&mut conn, t.world_id, bram).await.expect("query");
    assert_eq!(labels(&bram_knows), (vec![OGRE.to_string()], vec![]));
    assert!(bram_knows.secret_ids.is_empty());

    // Withdrawing the ogre takes it from everyone.
    sqlx::query!("DELETE FROM world_reveals WHERE id = $1", ogre[0].id)
        .execute(&mut *conn)
        .await
        .expect("withdraw");
    let bram_after = knowledge(&mut conn, t.world_id, bram).await.expect("query");
    assert!(bram_after.met.is_empty());
    // The player who holds Aria holds it for the reveal rules too.
    assert!(
        held_in_world_pg(&mut conn, t.player, t.world_id)
            .await
            .expect("query")
            .contains(&t.aria_actor)
    );
}

const OGRE: &str = crate::combat::fixtures::OGRE_NAME;

#[tokio::test]
async fn a_reveal_is_refused_for_what_is_not_in_the_world_or_not_an_npc() {
    let state = test_app_state();
    // `combat::fixtures::table` is the combat area's, on a Diesel connection.
    let (t, elsewhere) = {
        let mut d = try_test_connection().expect("connection");
        (table(&mut d), table(&mut d))
    };
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");

    let cases = [
        (
            RevealTarget::Actor,
            elsewhere.ogre_actor,
            vec![],
            RevealRefusal::NoSuchTarget,
        ),
        (
            RevealTarget::Actor,
            t.aria_actor,
            vec![],
            RevealRefusal::NotAnNpc,
        ),
        // Shown "to" an NPC, or to a character of another world: no.
        (
            RevealTarget::Actor,
            t.ogre_actor,
            vec![t.goblin_actor],
            RevealRefusal::NoSuchCharacter,
        ),
        (
            RevealTarget::Actor,
            t.ogre_actor,
            vec![elsewhere.aria_actor],
            RevealRefusal::NoSuchCharacter,
        ),
    ];
    for (target, id, to, refusal) in cases {
        assert_eq!(
            reveal(&mut conn, t.world_id, t.gm, target, id, &to)
                .await
                .expect("query")
                .expect_err("refused"),
            refusal
        );
    }
}

/// What one run of reveals left behind, in terms both versions share.
#[derive(Debug, PartialEq)]
struct RevealRun {
    /// Each call's outcome: the reveals' recipients by name, or the refusal.
    outcomes: Vec<Result<Vec<Option<&'static str>>, RevealRefusal>>,
    /// The objective's log, by action.
    log: Vec<String>,
}

/// The same reveals, against one table, through `reveal_sync` or the sqlx
/// twin. `reveal_sync` stays on Diesel while the objectives area calls it,
/// so this compares the two on Diesel fixtures (`combat::fixtures::table`
/// and `objectives::store::create` are other areas').
async fn reveal_run(state: &AppState, by_sqlx: bool) -> RevealRun {
    use crate::objectives::store::{self, ObjectiveDraft};
    use crate::schema::world_objective_log;

    let (t, elsewhere, pact, objective) = {
        let mut conn = state.db_pool.get().expect("connection");
        let t = table(&mut conn);
        let elsewhere = table(&mut conn);
        let pact = crate::test_support::insert_test_lore_entry(&mut conn, t.world_id, t.gm);
        let objective = store::create(
            &mut conn,
            t.world_id,
            t.gm,
            ObjectiveDraft {
                title: "Clear the chapel".into(),
                ..Default::default()
            },
        )
        .expect("objective")
        .id;
        (t, elsewhere, pact, objective)
    };
    let name = |actor: Option<Uuid>| match actor {
        None => None,
        Some(a) if a == t.aria_actor => Some("aria"),
        Some(_) => Some("someone else"),
    };
    let calls: Vec<(RevealTarget, Uuid, Vec<Uuid>)> = vec![
        (RevealTarget::Actor, t.ogre_actor, vec![]),
        (RevealTarget::LoreEntry, pact, vec![t.aria_actor]),
        // Twice: the second changes nothing.
        (RevealTarget::LoreEntry, pact, vec![t.aria_actor]),
        (RevealTarget::Objective, objective, vec![]),
        (RevealTarget::Objective, objective, vec![]),
        (RevealTarget::Actor, t.aria_actor, vec![]),
        (RevealTarget::Actor, elsewhere.ogre_actor, vec![]),
        (RevealTarget::LoreEntry, pact, vec![elsewhere.aria_actor]),
        (RevealTarget::Objective, Uuid::now_v7(), vec![]),
    ];
    let mut outcomes = Vec::new();
    for (target, id, to) in calls {
        let result = if by_sqlx {
            let mut pg = crate::db::acquire(&state.pg).await.expect("pg");
            reveal(&mut pg, t.world_id, t.gm, target, id, &to)
                .await
                .expect("sqlx")
        } else {
            let mut conn = state.db_pool.get().expect("connection");
            reveal_sync(&mut conn, t.world_id, t.gm, target, id, &to).expect("diesel")
        };
        outcomes.push(result.map(|reveals| reveals.iter().map(|r| name(r.to_actor_id)).collect()));
    }
    let mut conn = state.db_pool.get().expect("connection");
    let log = world_objective_log::table
        .filter(world_objective_log::objective_id.eq(objective))
        .order(world_objective_log::created_at)
        .select(world_objective_log::action)
        .load(&mut conn)
        .expect("log");
    RevealRun { outcomes, log }
}

/// Spec 109 T019: the sqlx twin shows, refuses and logs as `reveal_sync` does.
#[tokio::test]
async fn the_sqlx_reveal_does_what_the_diesel_one_does() {
    let state = crate::test_support::test_app_state();
    let by_diesel = reveal_run(&state, false).await;
    let by_sqlx = reveal_run(&state, true).await;
    assert_eq!(by_diesel.log, vec!["written", "shown"]);
    assert_eq!(by_diesel.outcomes[1], Ok(vec![Some("aria")]));
    assert_eq!(by_diesel.outcomes[5], Err(RevealRefusal::NotAnNpc));
    assert_eq!(by_sqlx, by_diesel);
}
