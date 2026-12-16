//! Spec 106 US6: every arrival records where it came from.

use super::{Reason, origins_pg, receipts_of_item_pg};
use crate::combat::fixtures::pg::table;
use crate::graphql::mutations_inventory::upsert_inventory_entry;
use crate::objectives::grant::{GrantDraft, Share, grant_pg, revoke_pg};
use crate::objectives::manifest::SystemRewards;
use crate::objectives::rewards::Kind;
use crate::objectives::store::{self, ObjectiveDraft};
use crate::test_support::pg::{insert_test_item, test_db};
use crate::test_support::test_app_state;

#[tokio::test]
async fn an_added_item_a_reward_and_a_revocation_are_each_traced() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut test_db());
    let rope = insert_test_item(&mut test_db(), t.world_id, t.gm);
    // `upsert_inventory_entry` is area B2's and still Diesel: on a Diesel
    // connection of its own (TODO(109): its twin).
    let (aria, gm) = (t.aria_actor, t.gm);
    tokio::task::spawn_blocking(move || {
        let mut dconn = test_app_state().db_pool.get().expect("connection");
        upsert_inventory_entry(&mut dconn, aria, rope, 1, gm, Reason::Added, None)
    })
    .await
    .expect("join")
    .expect("added");

    let objective = store::create_pg(
        &mut conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "Clear the chapel".into(),
            ..Default::default()
        },
    )
    .await
    .expect("objective")
    .id;
    let granted = grant_pg(
        &mut conn,
        &SystemRewards::default(),
        t.gm,
        GrantDraft {
            world_id: t.world_id,
            planned_reward_id: None,
            objective_id: Some(objective),
            task_id: None,
            kind: Some(Kind::Item),
            item_id: Some(rope),
            amount: Some(2),
            unit: None,
            title: None,
            body: None,
            actor_ids: vec![t.aria_actor],
            share: Share::Each,
        },
    )
    .await
    .expect("grant");
    revoke_pg(&mut conn, &SystemRewards::default(), t.gm, granted.grant.id)
        .await
        .expect("revoke");

    let moved = origins_pg(&mut conn, t.aria_actor).await.expect("origins");
    let seen: Vec<(String, i32)> = moved
        .iter()
        .map(|m| (m.reason.clone(), m.quantity))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("revoked".to_string(), -2),
            ("reward".to_string(), 2),
            ("added".to_string(), 1),
        ]
    );
    assert_eq!(moved[1].grant_id, Some(granted.grant.id));

    let arrivals = receipts_of_item_pg(&mut conn, rope)
        .await
        .expect("receipts");
    assert_eq!(arrivals.len(), 2, "arrivals only, not what was taken back");
}
