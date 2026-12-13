//! Spec 106 US5, research R5: who reads which step of the log.

use std::collections::HashSet;

use diesel::prelude::*;
use uuid::Uuid;

use super::log::{LogFilter, read_log};
use crate::auth::objective_visibility::ObjectiveSight;
use crate::auth::reveals::RevealTarget;
use crate::combat::fixtures::{FightTable, table};
use crate::graphql::reveals::reveal_sync;
use crate::objectives::grant::{GrantDraft, Share, grant};
use crate::objectives::manifest::SystemRewards;
use crate::objectives::rewards::Kind;
use crate::objectives::store::{self, ObjectiveDraft};
use crate::test_support::test_app_state;

fn objective(conn: &mut PgConnection, t: &FightTable, title: &str) -> Uuid {
    store::create(
        conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: title.into(),
            ..Default::default()
        },
    )
    .expect("objective")
    .id
}

fn filter(objective_id: Option<Uuid>, limit: i64) -> LogFilter {
    LogFilter {
        objective_id,
        actor_id: None,
        before: None,
        after: None,
        limit,
    }
}

fn actions(rows: &[super::log::ReadRow]) -> Vec<String> {
    rows.iter().map(|r| r.row.action.clone()).collect()
}

#[test]
fn a_player_reads_what_they_see_and_what_their_characters_received() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let shown = objective(&mut conn, &t, "Clear the chapel");
    let hidden = objective(&mut conn, &t, "The abbot's secret");
    reveal_sync(
        &mut conn,
        t.world_id,
        t.gm,
        RevealTarget::Objective,
        shown,
        &[],
    )
    .expect("db")
    .expect("shown");
    grant(
        &mut conn,
        &SystemRewards::default(),
        t.gm,
        GrantDraft {
            world_id: t.world_id,
            planned_reward_id: None,
            objective_id: Some(hidden),
            task_id: None,
            kind: Some(Kind::Text),
            item_id: None,
            amount: None,
            unit: None,
            title: None,
            body: Some("A quiet word".into()),
            actor_ids: vec![t.aria_actor, t.ogre_actor],
            share: Share::Each,
        },
    )
    .expect("grant");

    let gm = ObjectiveSight::game_master();
    let (all, _) = read_log(
        &mut conn,
        t.world_id,
        &gm,
        &HashSet::new(),
        &filter(None, 50),
    )
    .expect("gm log");
    assert_eq!(
        actions(&all),
        vec!["granted", "shown", "written", "written"]
    );

    let held: HashSet<Uuid> = [t.aria_actor].into();
    let sight = ObjectiveSight::for_held(&mut conn, t.world_id, &held).expect("sight");
    let (mine, _) =
        read_log(&mut conn, t.world_id, &sight, &held, &filter(None, 50)).expect("player log");
    assert_eq!(actions(&mine), vec!["granted", "shown"]);
    let granted = &mine[0];
    assert!(!granted.objective_visible, "the objective stays hidden");
    assert_eq!(
        granted.actor_ids,
        vec![t.aria_actor],
        "only their own character"
    );

    // Someone holding no recipient reads the reveal alone.
    let stranger: HashSet<Uuid> = HashSet::new();
    let sight = ObjectiveSight::for_held(&mut conn, t.world_id, &stranger).expect("sight");
    let (theirs, _) =
        read_log(&mut conn, t.world_id, &sight, &stranger, &filter(None, 50)).expect("log");
    assert_eq!(actions(&theirs), vec!["shown"]);
}

#[test]
fn the_log_narrows_by_objective_and_pages() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let a = objective(&mut conn, &t, "First");
    let _b = objective(&mut conn, &t, "Second");
    store::set_status(&mut conn, a, t.gm, store::COMPLETED).expect("complete");

    let gm = ObjectiveSight::game_master();
    let none = HashSet::new();
    let (of_a, _) = read_log(&mut conn, t.world_id, &gm, &none, &filter(Some(a), 50)).expect("a");
    assert_eq!(actions(&of_a), vec!["completed", "written"]);

    let (page, next) =
        read_log(&mut conn, t.world_id, &gm, &none, &filter(None, 2)).expect("page one");
    assert_eq!(page.len(), 2);
    let mut rest = filter(None, 2);
    rest.before = next;
    let (page_two, _) = read_log(&mut conn, t.world_id, &gm, &none, &rest).expect("page two");
    assert_eq!(actions(&page_two), vec!["written"]);
}
