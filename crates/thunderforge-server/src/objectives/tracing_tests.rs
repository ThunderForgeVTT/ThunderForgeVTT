//! Spec 106 US6: every arrival records where it came from.

use super::{Reason, origins, receipts_of_item};
use crate::combat::fixtures::table;
use crate::graphql::mutations_inventory::upsert_inventory_entry;
use crate::objectives::grant::{GrantDraft, Share, grant, revoke};
use crate::objectives::manifest::SystemRewards;
use crate::objectives::rewards::Kind;
use crate::objectives::store::{self, ObjectiveDraft};
use crate::test_support::{insert_test_item, test_app_state};

#[test]
fn an_added_item_a_reward_and_a_revocation_are_each_traced() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let rope = insert_test_item(&mut conn, t.world_id, t.gm);
    upsert_inventory_entry(&mut conn, t.aria_actor, rope, 1, t.gm, Reason::Added, None)
        .expect("added");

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
    let granted = grant(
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
    .expect("grant");
    revoke(&mut conn, &SystemRewards::default(), t.gm, granted.grant.id).expect("revoke");

    let moved = origins(&mut conn, t.aria_actor).expect("origins");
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

    let arrivals = receipts_of_item(&mut conn, rope).expect("receipts");
    assert_eq!(arrivals.len(), 2, "arrivals only, not what was taken back");
}
