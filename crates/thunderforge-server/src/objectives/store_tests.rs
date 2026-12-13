//! Spec 106 US1 and US3, below the API: writing, organising and settling
//! objectives, and the log steps each one records.

use diesel::prelude::*;
use uuid::Uuid;

use super::log::Action;
use super::store::{self, ListFilter, ObjectiveDraft, TaskDraft};
use crate::auth::objective_visibility::ObjectiveSight;
use crate::auth::viewer::Viewer;
use crate::combat::fixtures::{FightTable, table};
use crate::schema::{world_events, world_objective_log};
use crate::test_support::test_app_state;

fn draft(title: &str) -> ObjectiveDraft {
    ObjectiveDraft {
        title: title.into(),
        ..Default::default()
    }
}

fn actions(conn: &mut PgConnection, objective: Uuid) -> Vec<String> {
    world_objective_log::table
        .filter(world_objective_log::objective_id.eq(objective))
        .order(world_objective_log::created_at)
        .select(world_objective_log::action)
        .load(conn)
        .expect("log")
}

fn task(
    conn: &mut PgConnection,
    t: &FightTable,
    objective: Uuid,
    title: &str,
    hidden: bool,
) -> Uuid {
    store::add_task(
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
    .expect("task")
}

#[test]
fn writing_an_objective_logs_it_with_a_world_event() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = store::create(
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
    .expect("create");
    assert_eq!(o.title, "Clear the chapel");
    assert_eq!(o.tag_list(), vec!["main story".to_string()]);
    assert_eq!(actions(&mut conn, o.id), vec!["written"]);

    let event: Option<i64> = world_objective_log::table
        .filter(world_objective_log::objective_id.eq(o.id))
        .select(world_objective_log::world_event_id)
        .first(&mut conn)
        .expect("row");
    let code: i32 = world_events::table
        .find(event.expect("an event"))
        .select(world_events::event_code)
        .first(&mut conn)
        .expect("event");
    assert_eq!(code, crate::world_events::EVENT_CODE_OBJECTIVES_CHANGED);
}

#[test]
fn a_blank_title_a_stranger_giver_and_two_places_are_refused() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let other = table(&mut conn);
    assert!(store::create(&mut conn, t.world_id, t.gm, draft("  ")).is_err());
    let foreign = ObjectiveDraft {
        title: "x".into(),
        giver_actor_id: Some(other.goblin_actor),
        ..Default::default()
    };
    assert!(store::create(&mut conn, t.world_id, t.gm, foreign).is_err());
    let two_places = ObjectiveDraft {
        title: "x".into(),
        place_scene_id: Some(t.scene_id),
        place_lore_entry_id: Some(Uuid::now_v7()),
        ..Default::default()
    };
    assert!(store::create(&mut conn, t.world_id, t.gm, two_places).is_err());
}

#[test]
fn objectives_keep_the_order_the_game_master_gives_them() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let a = store::create(&mut conn, t.world_id, t.gm, draft("A"))
        .unwrap()
        .id;
    let b = store::create(&mut conn, t.world_id, t.gm, draft("B"))
        .unwrap()
        .id;
    let c = store::create(&mut conn, t.world_id, t.gm, draft("C"))
        .unwrap()
        .id;
    store::reorder(&mut conn, t.world_id, t.gm, &[c, a]).expect("reorder");
    let ids: Vec<Uuid> = store::list(&mut conn, t.world_id, &ListFilter::default())
        .unwrap()
        .into_iter()
        .map(|o| o.id)
        .collect();
    assert_eq!(ids, vec![c, a, b]);
}

#[test]
fn the_list_narrows_by_status_tag_and_words() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let chapel = store::create(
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
    .unwrap()
    .id;
    let caravan = store::create(&mut conn, t.world_id, t.gm, draft("Escort the caravan"))
        .unwrap()
        .id;
    store::set_status(&mut conn, caravan, t.gm, store::FAILED).unwrap();

    let ids = |conn: &mut PgConnection, filter: ListFilter| -> Vec<Uuid> {
        store::list(conn, t.world_id, &filter)
            .unwrap()
            .into_iter()
            .map(|o| o.id)
            .collect()
    };
    let active = ListFilter {
        status: Some(store::ACTIVE.into()),
        ..Default::default()
    };
    assert_eq!(ids(&mut conn, active), vec![chapel]);
    let tagged = ListFilter {
        tag: Some("Hollowmere".into()),
        ..Default::default()
    };
    assert_eq!(ids(&mut conn, tagged), vec![chapel]);
    let words = ListFilter {
        search: Some("CRYPT".into()),
        ..Default::default()
    };
    assert_eq!(ids(&mut conn, words), vec![chapel]);
}

#[test]
fn completing_leaves_sub_tasks_as_they_are_and_reopening_is_logged() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = store::create(&mut conn, t.world_id, t.gm, draft("Clear the chapel"))
        .unwrap()
        .id;
    let optional = task(&mut conn, &t, o, "Lift the curse", false);
    store::set_status(&mut conn, o, t.gm, store::COMPLETED).unwrap();
    store::set_status(&mut conn, o, t.gm, store::COMPLETED).unwrap();
    store::set_status(&mut conn, o, t.gm, store::ACTIVE).unwrap();

    let tasks = store::tasks_of(&mut conn, &[o]).unwrap();
    assert_eq!(
        tasks.iter().find(|x| x.id == optional).unwrap().status,
        store::OPEN
    );
    assert_eq!(
        actions(&mut conn, o),
        vec!["written", "completed", "reopened"]
    );
}

#[test]
fn a_hidden_sub_task_cleared_is_shown_and_one_failed_stays_hidden() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = store::create(&mut conn, t.world_id, t.gm, draft("Clear the chapel"))
        .unwrap()
        .id;
    crate::graphql::reveals::reveal_sync(
        &mut conn,
        t.world_id,
        t.gm,
        crate::auth::reveals::RevealTarget::Objective,
        o,
        &[],
    )
    .unwrap()
    .unwrap();
    let cleared = task(&mut conn, &t, o, "Find the relic", true);
    let failed = task(&mut conn, &t, o, "Lift the curse", true);
    let overridden = task(&mut conn, &t, o, "Spare the priest", true);

    store::settle_task(&mut conn, cleared, t.gm, store::CLEARED, None).unwrap();
    store::settle_task(&mut conn, failed, t.gm, store::FAILED, None).unwrap();
    store::settle_task(&mut conn, overridden, t.gm, store::CLEARED, Some(false)).unwrap();

    let player =
        ObjectiveSight::for_viewer(&mut conn, Viewer::caller(t.player, false), t.world_id).unwrap();
    assert!(player.sees_task(o, cleared, true));
    assert!(!player.sees_task(o, failed, true));
    assert!(!player.sees_task(o, overridden, true));

    let logged: Vec<String> = world_objective_log::table
        .filter(world_objective_log::task_id.eq(failed))
        .select(world_objective_log::action)
        .load(&mut conn)
        .unwrap();
    assert_eq!(logged, vec![Action::TaskFailed.as_db_str()]);
}

#[test]
fn deleting_an_objective_keeps_its_log_by_title() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = store::create(&mut conn, t.world_id, t.gm, draft("Escort the caravan"))
        .unwrap()
        .id;
    assert!(store::delete(&mut conn, o, t.gm).unwrap());
    let titles: Vec<(Option<Uuid>, String, String)> = world_objective_log::table
        .filter(world_objective_log::world_id.eq(t.world_id))
        .select((
            world_objective_log::objective_id,
            world_objective_log::objective_title,
            world_objective_log::action,
        ))
        .load(&mut conn)
        .unwrap();
    assert!(
        titles
            .iter()
            .all(|(id, title, _)| id.is_none() && title == "Escort the caravan")
    );
    assert!(titles.iter().any(|(_, _, action)| action == "deleted"));
}

#[test]
fn showing_and_withdrawing_are_steps_of_the_log_naming_who() {
    use crate::auth::reveals::RevealTarget;
    use crate::graphql::reveals::{reveal_sync, withdraw_sync};
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = store::create(&mut conn, t.world_id, t.gm, draft("Clear the chapel"))
        .unwrap()
        .id;
    let to = [t.aria_actor];
    let shown = reveal_sync(&mut conn, t.world_id, t.gm, RevealTarget::Objective, o, &to)
        .unwrap()
        .unwrap();
    // Twice is once: nothing new was shown, so nothing new is logged.
    reveal_sync(&mut conn, t.world_id, t.gm, RevealTarget::Objective, o, &to)
        .unwrap()
        .unwrap();
    assert!(withdraw_sync(&mut conn, t.world_id, t.gm, shown[0].id).unwrap());

    assert_eq!(actions(&mut conn, o), vec!["written", "shown", "withdrawn"]);
    let (actors, party): (Vec<Option<Uuid>>, bool) = world_objective_log::table
        .filter(world_objective_log::objective_id.eq(o))
        .filter(world_objective_log::action.eq("shown"))
        .select((
            world_objective_log::actor_ids,
            world_objective_log::to_party,
        ))
        .first(&mut conn)
        .unwrap();
    assert_eq!(actors, vec![Some(t.aria_actor)]);
    assert!(!party);
}
