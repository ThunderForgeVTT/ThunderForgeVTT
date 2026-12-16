//! Spec 106 US1: what the API hands each reader of an objective.

use super::*;
use crate::auth::reveals::RevealTarget;
use crate::combat::fixtures::FightTable;
use crate::combat::fixtures::pg::table;
use crate::objectives::store::{ObjectiveDraft, TaskDraft};
use crate::test_support::pg::test_db;
use crate::test_support::test_app_state;

async fn written(conn: &mut sqlx::PgConnection, t: &FightTable) -> (Uuid, Uuid) {
    let o = store::create_pg(
        &mut *conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "Clear the chapel".into(),
            giver_actor_id: Some(t.goblin_actor),
            ..Default::default()
        },
    )
    .await
    .expect("create")
    .id;
    let hidden = store::add_task_pg(
        &mut *conn,
        o,
        t.gm,
        TaskDraft {
            title: "Lift the curse".into(),
            hidden: true,
            ..Default::default()
        },
    )
    .await
    .expect("task");
    store::add_task_pg(
        &mut *conn,
        o,
        t.gm,
        TaskDraft {
            title: "Find the relic".into(),
            ..Default::default()
        },
    )
    .await
    .expect("task");
    (o, hidden)
}

async fn read(
    state: &AppState,
    conn: &mut sqlx::PgConnection,
    t: &FightTable,
    who: Uuid,
) -> Vec<GraphQLObjective> {
    let view = view_pg(state, &mut *conn, Viewer::caller(who, false), t.world_id)
        .await
        .expect("view");
    let rows = store::list_pg(&mut *conn, t.world_id, &ListFilter::default())
        .await
        .expect("list");
    objectives_view_pg(conn, &view, rows)
        .await
        .expect("objectives")
}

#[tokio::test]
async fn the_game_master_reads_everything_with_its_reveals() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut test_db());
    let (o, _) = written(&mut conn, &t).await;
    crate::graphql::reveals::reveal(&mut conn, t.world_id, t.gm, RevealTarget::Objective, o, &[])
        .await
        .unwrap()
        .unwrap();

    let gm = read(&state, &mut conn, &t, t.gm).await;
    assert_eq!(gm.len(), 1);
    assert_eq!(gm[0].tasks.len(), 2);
    assert!(gm[0].tasks.iter().any(|task| task.hidden));
    assert_eq!(gm[0].shown_to.len(), 1);
    assert!(gm[0].giver.is_some());
}

#[tokio::test]
async fn a_player_reads_nothing_until_shown_then_no_hidden_sub_task_and_no_reveals() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut test_db());
    let (o, hidden) = written(&mut conn, &t).await;
    assert!(read(&state, &mut conn, &t, t.player).await.is_empty());

    crate::graphql::reveals::reveal(&mut conn, t.world_id, t.gm, RevealTarget::Objective, o, &[])
        .await
        .unwrap()
        .unwrap();
    let player = read(&state, &mut conn, &t, t.player).await;
    assert_eq!(player.len(), 1);
    let titles: Vec<&str> = player[0].tasks.iter().map(|x| x.title.as_str()).collect();
    assert_eq!(titles, vec!["Find the relic"]);
    assert!(player[0].tasks.iter().all(|x| x.id != hidden && !x.hidden));
    assert!(player[0].shown_to.is_empty());
}
