//! Spec 106 US5, research R5: who reads which step of the log.

use std::collections::HashSet;

use sqlx::PgConnection;
use uuid::Uuid;

use super::log::{LogFilter, read_log_pg};
use crate::auth::objective_visibility::ObjectiveSight;
use crate::auth::reveals::RevealTarget;
use crate::combat::fixtures::FightTable;
use crate::combat::fixtures::pg::table;
use crate::graphql::reveals::reveal;
use crate::objectives::grant::{GrantDraft, Share, grant_pg};
use crate::objectives::manifest::SystemRewards;
use crate::objectives::rewards::Kind;
use crate::objectives::store::{self, ObjectiveDraft};
use crate::test_support::pg::test_db;
use crate::test_support::test_app_state;

async fn objective(conn: &mut PgConnection, t: &FightTable, title: &str) -> Uuid {
    store::create_pg(
        conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: title.into(),
            ..Default::default()
        },
    )
    .await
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

#[tokio::test]
async fn a_player_reads_what_they_see_and_what_their_characters_received() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut test_db());
    let shown = objective(&mut conn, &t, "Clear the chapel").await;
    let hidden = objective(&mut conn, &t, "The abbot's secret").await;
    reveal(
        &mut conn,
        t.world_id,
        t.gm,
        RevealTarget::Objective,
        shown,
        &[],
    )
    .await
    .expect("db")
    .expect("shown");
    grant_pg(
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
    .await
    .expect("grant");

    let gm = ObjectiveSight::game_master();
    let (all, _) = read_log_pg(
        &mut conn,
        t.world_id,
        &gm,
        &HashSet::new(),
        &filter(None, 50),
    )
    .await
    .expect("gm log");
    assert_eq!(
        actions(&all),
        vec!["granted", "shown", "written", "written"]
    );

    let held: HashSet<Uuid> = [t.aria_actor].into();
    let sight = ObjectiveSight::for_held_pg(&mut conn, t.world_id, &held)
        .await
        .expect("sight");
    let (mine, _) = read_log_pg(&mut conn, t.world_id, &sight, &held, &filter(None, 50))
        .await
        .expect("player log");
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
    let sight = ObjectiveSight::for_held_pg(&mut conn, t.world_id, &stranger)
        .await
        .expect("sight");
    let (theirs, _) = read_log_pg(&mut conn, t.world_id, &sight, &stranger, &filter(None, 50))
        .await
        .expect("log");
    assert_eq!(actions(&theirs), vec!["shown"]);
}

#[tokio::test]
async fn the_log_narrows_by_objective_and_pages() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut test_db());
    let a = objective(&mut conn, &t, "First").await;
    let _b = objective(&mut conn, &t, "Second").await;
    store::set_status_pg(&mut conn, a, t.gm, store::COMPLETED)
        .await
        .expect("complete");

    let gm = ObjectiveSight::game_master();
    let none = HashSet::new();
    let (of_a, _) = read_log_pg(&mut conn, t.world_id, &gm, &none, &filter(Some(a), 50))
        .await
        .expect("a");
    assert_eq!(actions(&of_a), vec!["completed", "written"]);

    let (page, next) = read_log_pg(&mut conn, t.world_id, &gm, &none, &filter(None, 2))
        .await
        .expect("page one");
    assert_eq!(page.len(), 2);
    let mut rest = filter(None, 2);
    rest.before = next;
    let (page_two, _) = read_log_pg(&mut conn, t.world_id, &gm, &none, &rest)
        .await
        .expect("page two");
    assert_eq!(actions(&page_two), vec!["written"]);
}
