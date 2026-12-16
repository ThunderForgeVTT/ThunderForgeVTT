//! Spec 106 US1 and US3, below the API: writing, organising and settling
//! objectives, and the log steps each one records.

use sqlx::PgConnection;
use uuid::Uuid;

use super::log::Action;
use super::store::{self, ListFilter, ObjectiveDraft, TaskDraft};
use crate::auth::objective_visibility::ObjectiveSight;
use crate::auth::reveals::RevealTarget;
use crate::auth::viewer::Viewer;
use crate::combat::fixtures::FightTable;
use crate::combat::fixtures::pg::table;
use crate::test_support::pg::test_db;
use crate::test_support::test_app_state;

/// The test's connection and a fight table.
async fn setup() -> (sqlx::pool::PoolConnection<sqlx::Postgres>, FightTable) {
    let state = test_app_state();
    let conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut test_db());
    (conn, t)
}

fn draft(title: &str) -> ObjectiveDraft {
    ObjectiveDraft {
        title: title.into(),
        ..Default::default()
    }
}

async fn actions(conn: &mut PgConnection, objective: Uuid) -> Vec<String> {
    sqlx::query_scalar!(
        "SELECT action FROM world_objective_log WHERE objective_id = $1 ORDER BY created_at",
        objective
    )
    .fetch_all(conn)
    .await
    .expect("log")
}

async fn task(
    conn: &mut PgConnection,
    t: &FightTable,
    objective: Uuid,
    title: &str,
    hidden: bool,
) -> Uuid {
    store::add_task_pg(
        conn,
        objective,
        t.gm,
        TaskDraft {
            title: title.into(),
            hidden,
            optional: hidden,
            ..Default::default()
        },
    )
    .await
    .expect("task")
}

#[tokio::test]
async fn writing_an_objective_logs_it_with_a_world_event() {
    let (mut conn, t) = setup().await;
    let o = store::create_pg(
        &mut conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "  Clear the chapel  ".into(),
            body: "For [[Aria]]".into(),
            giver_actor_id: Some(t.goblin_actor),
            tags: vec!["Main Story".into(), "main story".into(), " ".into()],
            ..Default::default()
        },
    )
    .await
    .expect("create");
    assert_eq!(o.title, "Clear the chapel");
    assert_eq!(o.tag_list(), vec!["main story".to_string()]);
    assert_eq!(actions(&mut conn, o.id).await, vec!["written"]);

    let event: Option<i64> = sqlx::query_scalar!(
        "SELECT world_event_id FROM world_objective_log WHERE objective_id = $1 LIMIT 1",
        o.id
    )
    .fetch_one(&mut *conn)
    .await
    .expect("row");
    let code: i32 = sqlx::query_scalar!(
        "SELECT event_code FROM world_events WHERE id = $1",
        event.expect("an event")
    )
    .fetch_one(&mut *conn)
    .await
    .expect("event");
    assert_eq!(code, crate::world_events::EVENT_CODE_OBJECTIVES_CHANGED);
}

#[tokio::test]
async fn a_blank_title_a_stranger_giver_and_two_places_are_refused() {
    let (mut conn, t) = setup().await;
    let other = table(&mut test_db());
    assert!(
        store::create_pg(&mut conn, t.world_id, t.gm, draft("  "))
            .await
            .is_err()
    );
    let foreign = ObjectiveDraft {
        title: "x".into(),
        giver_actor_id: Some(other.goblin_actor),
        ..Default::default()
    };
    assert!(
        store::create_pg(&mut conn, t.world_id, t.gm, foreign)
            .await
            .is_err()
    );
    let two_places = ObjectiveDraft {
        title: "x".into(),
        place_scene_id: Some(t.scene_id),
        place_lore_entry_id: Some(Uuid::now_v7()),
        ..Default::default()
    };
    assert!(
        store::create_pg(&mut conn, t.world_id, t.gm, two_places)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn objectives_keep_the_order_the_game_master_gives_them() {
    let (mut conn, t) = setup().await;
    let mut ids = Vec::new();
    for title in ["A", "B", "C"] {
        ids.push(
            store::create_pg(&mut conn, t.world_id, t.gm, draft(title))
                .await
                .unwrap()
                .id,
        );
    }
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    store::reorder_pg(&mut conn, t.world_id, t.gm, &[c, a])
        .await
        .expect("reorder");
    let ids: Vec<Uuid> = store::list_pg(&mut conn, t.world_id, &ListFilter::default())
        .await
        .unwrap()
        .into_iter()
        .map(|o| o.id)
        .collect();
    assert_eq!(ids, vec![c, a, b]);
}

async fn ids(conn: &mut PgConnection, world_id: Uuid, filter: ListFilter) -> Vec<Uuid> {
    store::list_pg(conn, world_id, &filter)
        .await
        .unwrap()
        .into_iter()
        .map(|o| o.id)
        .collect()
}

#[tokio::test]
async fn the_list_narrows_by_status_tag_and_words() {
    let (mut conn, t) = setup().await;
    let chapel = store::create_pg(
        &mut conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "Clear the chapel".into(),
            body: "Ghouls in the crypt".into(),
            tags: vec!["hollowmere".into()],
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .id;
    let caravan = store::create_pg(&mut conn, t.world_id, t.gm, draft("Escort the caravan"))
        .await
        .unwrap()
        .id;
    store::set_status_pg(&mut conn, caravan, t.gm, store::FAILED)
        .await
        .unwrap();

    let active = ListFilter {
        status: Some(store::ACTIVE.into()),
        ..Default::default()
    };
    assert_eq!(ids(&mut conn, t.world_id, active).await, vec![chapel]);
    let tagged = ListFilter {
        tag: Some("Hollowmere".into()),
        ..Default::default()
    };
    assert_eq!(ids(&mut conn, t.world_id, tagged).await, vec![chapel]);
    let words = ListFilter {
        search: Some("CRYPT".into()),
        ..Default::default()
    };
    assert_eq!(ids(&mut conn, t.world_id, words).await, vec![chapel]);
}

#[tokio::test]
async fn completing_leaves_sub_tasks_as_they_are_and_reopening_is_logged() {
    let (mut conn, t) = setup().await;
    let o = store::create_pg(&mut conn, t.world_id, t.gm, draft("Clear the chapel"))
        .await
        .unwrap()
        .id;
    let optional = task(&mut conn, &t, o, "Lift the curse", false).await;
    store::set_status_pg(&mut conn, o, t.gm, store::COMPLETED)
        .await
        .unwrap();
    store::set_status_pg(&mut conn, o, t.gm, store::COMPLETED)
        .await
        .unwrap();
    store::set_status_pg(&mut conn, o, t.gm, store::ACTIVE)
        .await
        .unwrap();

    let tasks = store::tasks_of_pg(&mut conn, &[o]).await.unwrap();
    assert_eq!(
        tasks.iter().find(|x| x.id == optional).unwrap().status,
        store::OPEN
    );
    assert_eq!(
        actions(&mut conn, o).await,
        vec!["written", "completed", "reopened"]
    );
}

#[tokio::test]
async fn a_hidden_sub_task_cleared_is_shown_and_one_failed_stays_hidden() {
    let (mut conn, t) = setup().await;
    let o = store::create_pg(&mut conn, t.world_id, t.gm, draft("Clear the chapel"))
        .await
        .unwrap()
        .id;
    crate::graphql::reveals::reveal(&mut conn, t.world_id, t.gm, RevealTarget::Objective, o, &[])
        .await
        .unwrap()
        .unwrap();
    let cleared = task(&mut conn, &t, o, "Find the relic", true).await;
    let failed = task(&mut conn, &t, o, "Lift the curse", true).await;
    let overridden = task(&mut conn, &t, o, "Spare the priest", true).await;

    store::settle_task_pg(&mut conn, cleared, t.gm, store::CLEARED, None)
        .await
        .unwrap();
    store::settle_task_pg(&mut conn, failed, t.gm, store::FAILED, None)
        .await
        .unwrap();
    store::settle_task_pg(&mut conn, overridden, t.gm, store::CLEARED, Some(false))
        .await
        .unwrap();

    let player =
        ObjectiveSight::for_viewer_pg(&mut conn, Viewer::caller(t.player, false), t.world_id)
            .await
            .unwrap();
    assert!(player.sees_task(o, cleared, true));
    assert!(!player.sees_task(o, failed, true));
    assert!(!player.sees_task(o, overridden, true));

    let logged: Vec<String> = sqlx::query_scalar!(
        "SELECT action FROM world_objective_log WHERE task_id = $1",
        failed
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert_eq!(logged, vec![Action::TaskFailed.as_db_str()]);
}

#[tokio::test]
async fn deleting_an_objective_keeps_its_log_by_title() {
    let (mut conn, t) = setup().await;
    let o = store::create_pg(&mut conn, t.world_id, t.gm, draft("Escort the caravan"))
        .await
        .unwrap()
        .id;
    assert!(store::delete_pg(&mut conn, o, t.gm).await.unwrap());
    let titles = sqlx::query!(
        "SELECT objective_id, objective_title, action FROM world_objective_log
         WHERE world_id = $1",
        t.world_id
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert!(
        titles
            .iter()
            .all(|r| r.objective_id.is_none() && r.objective_title == "Escort the caravan")
    );
    assert!(titles.iter().any(|r| r.action == "deleted"));
}

#[tokio::test]
async fn showing_and_withdrawing_are_steps_of_the_log_naming_who() {
    use crate::graphql::reveals::{reveal, withdraw_sync};
    let (mut conn, t) = setup().await;
    let o = store::create_pg(&mut conn, t.world_id, t.gm, draft("Clear the chapel"))
        .await
        .unwrap()
        .id;
    let to = [t.aria_actor];
    let shown = reveal(&mut conn, t.world_id, t.gm, RevealTarget::Objective, o, &to)
        .await
        .unwrap()
        .unwrap();
    // Twice is once: nothing new was shown, so nothing new is logged.
    reveal(&mut conn, t.world_id, t.gm, RevealTarget::Objective, o, &to)
        .await
        .unwrap()
        .unwrap();
    // `withdraw_sync` is area C's and still Diesel: driven on a Diesel
    // connection of its own (TODO(109): its twin).
    let (world_id, gm, reveal_id) = (t.world_id, t.gm, shown[0].id);
    let withdrawn = tokio::task::spawn_blocking(move || {
        let mut dconn = test_app_state().db_pool.get().expect("connection");
        withdraw_sync(&mut dconn, world_id, gm, reveal_id)
    })
    .await
    .expect("join")
    .unwrap();
    assert!(withdrawn);

    assert_eq!(
        actions(&mut conn, o).await,
        vec!["written", "shown", "withdrawn"]
    );
    let row = sqlx::query!(
        r#"SELECT actor_ids AS "actor_ids: Vec<Option<Uuid>>", to_party
           FROM world_objective_log WHERE objective_id = $1 AND action = 'shown' LIMIT 1"#,
        o
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(row.actor_ids, vec![Some(t.aria_actor)]);
    assert!(!row.to_party);
}
