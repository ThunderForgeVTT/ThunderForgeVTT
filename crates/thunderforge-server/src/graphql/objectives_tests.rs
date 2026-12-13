//! Spec 106 US1: what the API hands each reader of an objective.

use super::*;
use crate::auth::reveals::RevealTarget;
use crate::combat::fixtures::{FightTable, table};
use crate::objectives::store::{ObjectiveDraft, TaskDraft};
use crate::test_support::test_app_state;

fn written(conn: &mut PgConnection, t: &FightTable) -> (Uuid, Uuid) {
    let o = store::create(
        conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "Clear the chapel".into(),
            giver_actor_id: Some(t.goblin_actor),
            ..Default::default()
        },
    )
    .expect("create")
    .id;
    let hidden = store::add_task(
        conn,
        o,
        t.gm,
        TaskDraft {
            title: "Lift the curse".into(),
            hidden: true,
            ..Default::default()
        },
    )
    .expect("task");
    store::add_task(
        conn,
        o,
        t.gm,
        TaskDraft {
            title: "Find the relic".into(),
            ..Default::default()
        },
    )
    .expect("task");
    (o, hidden)
}

fn read(conn: &mut PgConnection, t: &FightTable, who: Uuid) -> Vec<GraphQLObjective> {
    let view = View::new(
        conn,
        Viewer::caller(who, false),
        t.world_id,
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/systems"),
    )
    .expect("view");
    let rows = store::list(conn, t.world_id, &ListFilter::default()).expect("list");
    objectives_view(conn, &view, rows).expect("objectives")
}

#[test]
fn the_game_master_reads_everything_with_its_reveals() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let (o, _) = written(&mut conn, &t);
    crate::graphql::reveals::reveal_sync(
        &mut conn,
        t.world_id,
        t.gm,
        RevealTarget::Objective,
        o,
        &[],
    )
    .unwrap()
    .unwrap();

    let gm = read(&mut conn, &t, t.gm);
    assert_eq!(gm.len(), 1);
    assert_eq!(gm[0].tasks.len(), 2);
    assert!(gm[0].tasks.iter().any(|task| task.hidden));
    assert_eq!(gm[0].shown_to.len(), 1);
    assert!(gm[0].giver.is_some());
}

#[test]
fn a_player_reads_nothing_until_shown_then_no_hidden_sub_task_and_no_reveals() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let (o, hidden) = written(&mut conn, &t);
    assert!(read(&mut conn, &t, t.player).is_empty());

    crate::graphql::reveals::reveal_sync(
        &mut conn,
        t.world_id,
        t.gm,
        RevealTarget::Objective,
        o,
        &[],
    )
    .unwrap()
    .unwrap();
    let player = read(&mut conn, &t, t.player);
    assert_eq!(player.len(), 1);
    let titles: Vec<&str> = player[0].tasks.iter().map(|x| x.title.as_str()).collect();
    assert_eq!(titles, vec!["Find the relic"]);
    assert!(player[0].tasks.iter().all(|x| x.id != hidden && !x.hidden));
    assert!(player[0].shown_to.is_empty());
}
