//! Spec 106 (R2, FR-007, FR-009, FR-010): an objective reaches a player
//! only once it is shown to the party or to a character they hold; a hidden
//! sub-task needs a reveal of its own; the Game Master sees everything.
//!
//! The table is the fight fixture: a Game Master, a player who plays Aria,
//! and a stranger who is a member and holds nothing.
//!
//! The fixture, the objectives and a withdrawal are other areas' writers, on
//! a Diesel connection; the sight under test reads through sqlx.

use super::*;
use crate::combat::fixtures::{FightTable, table};
use crate::objectives::store::{self, ObjectiveDraft, TaskDraft};
use crate::test_support::{test_app_state, try_test_connection};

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

async fn reveal(
    conn: &mut sqlx::PgConnection,
    t: &FightTable,
    target: RevealTarget,
    id: Uuid,
    to: Option<Uuid>,
) {
    let to: Vec<Uuid> = to.into_iter().collect();
    crate::graphql::reveals::reveal(conn, t.world_id, t.gm, target, id, &to)
        .await
        .expect("db")
        .expect("reveal");
}

async fn sight(conn: &mut sqlx::PgConnection, t: &FightTable, who: Uuid) -> ObjectiveSight {
    ObjectiveSight::for_viewer_pg(conn, Viewer::caller(who, false), t.world_id)
        .await
        .expect("sight")
}

use crate::auth::reveals::RevealTarget;

#[tokio::test]
async fn the_game_master_sees_every_objective_and_sub_task() {
    let state = test_app_state();
    let mut d = try_test_connection().expect("connection");
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let t = table(&mut d);
    let o = objective(&mut d, &t);
    let hidden = task(&mut d, &t, o, true);

    let gm = sight(&mut conn, &t, t.gm).await;
    assert!(gm.sees_objective(o));
    assert!(gm.sees_task(o, hidden, true));
    assert!(!gm.secret_objective(o));
}

#[tokio::test]
async fn a_new_objective_is_hidden_from_every_player() {
    let state = test_app_state();
    let mut d = try_test_connection().expect("connection");
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let t = table(&mut d);
    let o = objective(&mut d, &t);

    for who in [t.player, t.stranger] {
        let s = sight(&mut conn, &t, who).await;
        assert!(!s.sees_objective(o));
        assert!(
            s.visible_objective_ids_pg(&mut conn, t.world_id)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[tokio::test]
async fn shown_to_the_party_it_reaches_every_member_without_its_hidden_sub_task() {
    let state = test_app_state();
    let mut d = try_test_connection().expect("connection");
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let t = table(&mut d);
    let o = objective(&mut d, &t);
    let open = task(&mut d, &t, o, false);
    let hidden = task(&mut d, &t, o, true);
    reveal(&mut conn, &t, RevealTarget::Objective, o, None).await;

    for who in [t.player, t.stranger] {
        let s = sight(&mut conn, &t, who).await;
        assert!(s.sees_objective(o));
        assert!(s.sees_task(o, open, false));
        assert!(!s.sees_task(o, hidden, true));
        assert!(!s.secret_objective(o));
    }
}

#[tokio::test]
async fn a_secret_sub_task_reaches_only_the_player_of_that_character() {
    let state = test_app_state();
    let mut d = try_test_connection().expect("connection");
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let t = table(&mut d);
    let o = objective(&mut d, &t);
    let hidden = task(&mut d, &t, o, true);
    reveal(&mut conn, &t, RevealTarget::Objective, o, None).await;
    reveal(
        &mut conn,
        &t,
        RevealTarget::ObjectiveTask,
        hidden,
        Some(t.aria_actor),
    )
    .await;

    let player = sight(&mut conn, &t, t.player).await;
    assert!(player.sees_task(o, hidden, true));
    assert!(player.secret_task(hidden));
    assert!(
        !sight(&mut conn, &t, t.stranger)
            .await
            .sees_task(o, hidden, true)
    );
}

#[tokio::test]
async fn a_sub_task_shown_without_its_objective_stays_unseen() {
    let state = test_app_state();
    let mut d = try_test_connection().expect("connection");
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let t = table(&mut d);
    let o = objective(&mut d, &t);
    let hidden = task(&mut d, &t, o, true);
    reveal(&mut conn, &t, RevealTarget::ObjectiveTask, hidden, None).await;

    let player = sight(&mut conn, &t, t.player).await;
    assert!(!player.sees_objective(o));
    assert!(!player.sees_task(o, hidden, true));
}

#[tokio::test]
async fn an_objective_shown_to_aria_is_a_secret_the_stranger_never_sees() {
    let state = test_app_state();
    let mut d = try_test_connection().expect("connection");
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let t = table(&mut d);
    let o = objective(&mut d, &t);
    reveal(
        &mut conn,
        &t,
        RevealTarget::Objective,
        o,
        Some(t.aria_actor),
    )
    .await;

    let player = sight(&mut conn, &t, t.player).await;
    assert!(player.sees_objective(o));
    assert!(player.secret_objective(o));
    assert!(!sight(&mut conn, &t, t.stranger).await.sees_objective(o));
}

#[tokio::test]
async fn withdrawn_it_is_gone_again() {
    let state = test_app_state();
    let mut d = try_test_connection().expect("connection");
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let t = table(&mut d);
    let o = objective(&mut d, &t);
    reveal(&mut conn, &t, RevealTarget::Objective, o, None).await;
    let reveal_id = sqlx::query_scalar!(
        "SELECT id FROM world_reveals WHERE target_objective_id = $1 LIMIT 1",
        o,
    )
    .fetch_one(&mut *conn)
    .await
    .expect("reveal row");
    assert!(crate::graphql::reveals::withdraw_sync(&mut d, t.world_id, t.gm, reveal_id).unwrap());

    assert!(!sight(&mut conn, &t, t.player).await.sees_objective(o));
}

#[tokio::test]
async fn seeing_as_a_player_the_game_master_reads_exactly_the_players_sight() {
    let state = test_app_state();
    let mut d = try_test_connection().expect("connection");
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let t = table(&mut d);
    let shown = objective(&mut d, &t);
    let unshown = objective(&mut d, &t);
    reveal(
        &mut conn,
        &t,
        RevealTarget::Objective,
        shown,
        Some(t.aria_actor),
    )
    .await;

    let as_player = Viewer {
        user_id: t.player,
        is_admin: false,
        viewing_as: true,
        as_character: None,
    };
    let s = ObjectiveSight::for_viewer_pg(&mut conn, as_player, t.world_id)
        .await
        .expect("sight");
    assert!(s.sees_objective(shown));
    assert!(!s.sees_objective(unshown));
    assert!(!s.runs_world());
}
