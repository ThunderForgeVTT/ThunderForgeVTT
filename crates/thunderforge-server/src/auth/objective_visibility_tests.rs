//! Spec 106 (R2, FR-007, FR-009, FR-010): an objective reaches a player
//! only once it is shown to the party or to a character they hold; a hidden
//! sub-task needs a reveal of its own; the Game Master sees everything.
//!
//! The table is the fight fixture: a Game Master, a player who plays Aria,
//! and a stranger who is a member and holds nothing.

use super::*;
use crate::combat::fixtures::{FightTable, table};
use crate::objectives::store::{self, ObjectiveDraft, TaskDraft};
use crate::test_support::test_app_state;

fn objective(conn: &mut PgConnection, t: &FightTable) -> Uuid {
    store::create(
        conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "Clear the chapel of ghouls".into(),
            ..Default::default()
        },
    )
    .expect("create")
    .id
}

fn task(conn: &mut PgConnection, t: &FightTable, objective: Uuid, hidden: bool) -> Uuid {
    store::add_task(
        conn,
        objective,
        t.gm,
        TaskDraft {
            title: "Lift the curse".into(),
            hidden,
            ..Default::default()
        },
    )
    .expect("task")
}

fn reveal(
    conn: &mut PgConnection,
    t: &FightTable,
    target: RevealTarget,
    id: Uuid,
    to: Option<Uuid>,
) {
    let to: Vec<Uuid> = to.into_iter().collect();
    crate::graphql::reveals::reveal_sync(conn, t.world_id, t.gm, target, id, &to)
        .expect("db")
        .expect("reveal");
}

fn sight(conn: &mut PgConnection, t: &FightTable, who: Uuid) -> ObjectiveSight {
    ObjectiveSight::for_viewer(conn, Viewer::caller(who, false), t.world_id).expect("sight")
}

use crate::auth::reveals::RevealTarget;

#[test]
fn the_game_master_sees_every_objective_and_sub_task() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    let hidden = task(&mut conn, &t, o, true);

    let gm = sight(&mut conn, &t, t.gm);
    assert!(gm.sees_objective(o));
    assert!(gm.sees_task(o, hidden, true));
    assert!(!gm.secret_objective(o));
}

#[test]
fn a_new_objective_is_hidden_from_every_player() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);

    for who in [t.player, t.stranger] {
        let s = sight(&mut conn, &t, who);
        assert!(!s.sees_objective(o));
        assert!(
            s.visible_objective_ids(&mut conn, t.world_id)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn shown_to_the_party_it_reaches_every_member_without_its_hidden_sub_task() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    let open = task(&mut conn, &t, o, false);
    let hidden = task(&mut conn, &t, o, true);
    reveal(&mut conn, &t, RevealTarget::Objective, o, None);

    for who in [t.player, t.stranger] {
        let s = sight(&mut conn, &t, who);
        assert!(s.sees_objective(o));
        assert!(s.sees_task(o, open, false));
        assert!(!s.sees_task(o, hidden, true));
        assert!(!s.secret_objective(o));
    }
}

#[test]
fn a_secret_sub_task_reaches_only_the_player_of_that_character() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    let hidden = task(&mut conn, &t, o, true);
    reveal(&mut conn, &t, RevealTarget::Objective, o, None);
    reveal(
        &mut conn,
        &t,
        RevealTarget::ObjectiveTask,
        hidden,
        Some(t.aria_actor),
    );

    let player = sight(&mut conn, &t, t.player);
    assert!(player.sees_task(o, hidden, true));
    assert!(player.secret_task(hidden));
    assert!(!sight(&mut conn, &t, t.stranger).sees_task(o, hidden, true));
}

#[test]
fn a_sub_task_shown_without_its_objective_stays_unseen() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    let hidden = task(&mut conn, &t, o, true);
    reveal(&mut conn, &t, RevealTarget::ObjectiveTask, hidden, None);

    let player = sight(&mut conn, &t, t.player);
    assert!(!player.sees_objective(o));
    assert!(!player.sees_task(o, hidden, true));
}

#[test]
fn an_objective_shown_to_aria_is_a_secret_the_stranger_never_sees() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    reveal(
        &mut conn,
        &t,
        RevealTarget::Objective,
        o,
        Some(t.aria_actor),
    );

    let player = sight(&mut conn, &t, t.player);
    assert!(player.sees_objective(o));
    assert!(player.secret_objective(o));
    assert!(!sight(&mut conn, &t, t.stranger).sees_objective(o));
}

#[test]
fn withdrawn_it_is_gone_again() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    reveal(&mut conn, &t, RevealTarget::Objective, o, None);
    let reveal_id: Uuid = crate::schema::world_reveals::table
        .filter(crate::schema::world_reveals::target_objective_id.eq(o))
        .select(crate::schema::world_reveals::id)
        .first(&mut conn)
        .expect("reveal row");
    assert!(
        crate::graphql::reveals::withdraw_sync(&mut conn, t.world_id, t.gm, reveal_id).unwrap()
    );

    assert!(!sight(&mut conn, &t, t.player).sees_objective(o));
}

#[test]
fn seeing_as_a_player_the_game_master_reads_exactly_the_players_sight() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let shown = objective(&mut conn, &t);
    let unshown = objective(&mut conn, &t);
    reveal(
        &mut conn,
        &t,
        RevealTarget::Objective,
        shown,
        Some(t.aria_actor),
    );

    let as_player = Viewer {
        user_id: t.player,
        is_admin: false,
        viewing_as: true,
        as_character: None,
    };
    let s = ObjectiveSight::for_viewer(&mut conn, as_player, t.world_id).expect("sight");
    assert!(s.sees_objective(shown));
    assert!(!s.sees_objective(unshown));
    assert!(!s.runs_world());
}
