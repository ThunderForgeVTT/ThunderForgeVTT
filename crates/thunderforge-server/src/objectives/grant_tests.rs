//! Spec 106 US4, below the API: a grant applies and records in one step, a
//! planned reward is granted once, revoking takes back what is still there.

use diesel::prelude::*;
use uuid::Uuid;

use super::{GrantDraft, Share, grant, revoke, split};
use crate::combat::fixtures::{FightTable, table};
use crate::objectives::manifest::{SystemRewards, rewards_for_system};
use crate::objectives::rewards::{self, Kind, RewardDraft};
use crate::objectives::store::{self, ObjectiveDraft};
use crate::schema::{
    world_actor_inventory, world_actor_system_data, world_inventory_movements, world_objective_log,
    world_reward_grants,
};
use crate::test_support::{insert_test_item, test_app_state};

fn units() -> SystemRewards {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/systems");
    (*rewards_for_system(dir, "dnd5e")).clone()
}

fn objective(conn: &mut PgConnection, t: &FightTable) -> Uuid {
    store::create(
        conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "Clear the chapel".into(),
            ..Default::default()
        },
    )
    .expect("objective")
    .id
}

fn draft(t: &FightTable, objective: Uuid, kind: Kind, to: Vec<Uuid>) -> GrantDraft {
    GrantDraft {
        world_id: t.world_id,
        planned_reward_id: None,
        objective_id: Some(objective),
        task_id: None,
        kind: Some(kind),
        item_id: None,
        amount: None,
        unit: None,
        title: None,
        body: None,
        actor_ids: to,
        share: Share::Each,
    }
}

fn gold(conn: &mut PgConnection, actor: Uuid) -> i64 {
    let data: Option<serde_json::Value> = world_actor_system_data::table
        .filter(world_actor_system_data::actor_id.eq(actor))
        .select(world_actor_system_data::resource_data)
        .first(conn)
        .expect("sheet");
    data.and_then(|d| d.pointer("/coins/gp").and_then(|v| v.as_i64()))
        .unwrap_or(0)
}

fn held(conn: &mut PgConnection, actor: Uuid, item: Uuid) -> i32 {
    world_actor_inventory::table
        .filter(world_actor_inventory::actor_id.eq(actor))
        .filter(world_actor_inventory::item_id.eq(item))
        .select(world_actor_inventory::quantity)
        .first(conn)
        .optional()
        .expect("inventory")
        .unwrap_or(0)
}

#[test]
fn a_shared_amount_splits_with_the_remainder_to_the_first_listed() {
    assert_eq!(split(100, 3, Share::Shared), vec![34, 33, 33]);
    assert_eq!(split(5, 2, Share::Each), vec![5, 5]);
    assert_eq!(split(2, 3, Share::Shared), vec![1, 1, 0]);
}

#[test]
fn currency_lands_on_the_sheet_with_the_grant_and_comes_back_off_it() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    let before = (gold(&mut conn, t.aria_actor), gold(&mut conn, t.ogre_actor));

    let mut d = draft(&t, o, Kind::Currency, vec![t.aria_actor, t.ogre_actor]);
    d.amount = Some(101);
    d.unit = Some("gp".into());
    d.share = Share::Shared;
    let granted = grant(&mut conn, &units(), t.gm, d).expect("grant");
    assert_eq!(
        granted
            .receipts
            .iter()
            .map(|r| r.amount)
            .collect::<Vec<_>>(),
        vec![51, 50]
    );
    assert_eq!(gold(&mut conn, t.aria_actor), before.0 + 51);
    assert_eq!(gold(&mut conn, t.ogre_actor), before.1 + 50);
    assert_eq!(granted.grant.unit_label.as_deref(), Some("Gold pieces"));

    let logged: Vec<String> = world_objective_log::table
        .filter(world_objective_log::grant_id.eq(granted.grant.id))
        .select(world_objective_log::action)
        .load(&mut conn)
        .expect("log");
    assert_eq!(logged, vec!["granted"]);

    let back = revoke(&mut conn, &units(), t.gm, granted.grant.id).expect("revoke");
    assert!(back.grant.revoked_at.is_some());
    assert_eq!(gold(&mut conn, t.aria_actor), before.0);
    assert!(back.receipts.iter().all(|r| r.shortfall == 0));
    assert!(revoke(&mut conn, &units(), t.gm, granted.grant.id).is_err());
}

#[test]
fn an_item_given_away_since_is_named_as_what_could_not_be_taken_back() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    let ring = insert_test_item(&mut conn, t.world_id, t.gm);

    let mut d = draft(&t, o, Kind::Item, vec![t.aria_actor]);
    d.item_id = Some(ring);
    d.amount = Some(2);
    let granted = grant(&mut conn, &units(), t.gm, d).expect("grant");
    assert_eq!(held(&mut conn, t.aria_actor, ring), 2);
    let reasons: Vec<String> = world_inventory_movements::table
        .filter(world_inventory_movements::grant_id.eq(granted.grant.id))
        .select(world_inventory_movements::reason)
        .load(&mut conn)
        .expect("movements");
    assert_eq!(reasons, vec!["reward"]);

    // One of the two was handed on.
    diesel::update(
        world_actor_inventory::table
            .filter(world_actor_inventory::actor_id.eq(t.aria_actor))
            .filter(world_actor_inventory::item_id.eq(ring)),
    )
    .set(world_actor_inventory::quantity.eq(1))
    .execute(&mut conn)
    .expect("give one away");

    let back = revoke(&mut conn, &units(), t.gm, granted.grant.id).expect("revoke");
    assert_eq!(held(&mut conn, t.aria_actor, ring), 0);
    assert_eq!(back.receipts[0].taken_back, 1);
    assert_eq!(back.receipts[0].shortfall, 1);
    let detail: Option<String> = world_objective_log::table
        .filter(world_objective_log::grant_id.eq(granted.grant.id))
        .filter(world_objective_log::action.eq("revoked"))
        .select(world_objective_log::detail)
        .first(&mut conn)
        .expect("revoked step");
    assert!(
        detail
            .unwrap_or_default()
            .contains("could not take back 1 of 2 from Aria")
    );
}

#[test]
fn a_planned_reward_is_granted_once_and_the_refusal_names_who_has_it() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    let planned = rewards::add(
        &mut conn,
        &units(),
        o,
        t.gm,
        RewardDraft {
            task_id: None,
            kind: Kind::Boon,
            item_id: None,
            amount: None,
            unit: None,
            title: Some("The abbot's favour".into()),
            body: None,
            known: false,
        },
    )
    .expect("plan");

    let mut d = draft(&t, o, Kind::Text, vec![t.aria_actor]);
    d.planned_reward_id = Some(planned);
    d.kind = None;
    let first = grant(&mut conn, &units(), t.gm, d.clone()).expect("first grant");
    assert_eq!(first.grant.kind, "boon");
    assert_eq!(first.grant.title.as_deref(), Some("The abbot's favour"));
    let again = grant(&mut conn, &units(), t.gm, d.clone()).unwrap_err().0;
    assert!(again.contains("already granted, to Aria"), "{again}");

    revoke(&mut conn, &units(), t.gm, first.grant.id).expect("revoke");
    grant(&mut conn, &units(), t.gm, d).expect("granted again once taken back");
}

#[test]
fn a_failure_on_one_recipient_records_nothing_for_any() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = objective(&mut conn, &t);
    let before = gold(&mut conn, t.aria_actor);

    let mut d = draft(&t, o, Kind::Currency, vec![t.aria_actor, Uuid::now_v7()]);
    d.amount = Some(10);
    d.unit = Some("gp".into());
    assert!(grant(&mut conn, &units(), t.gm, d.clone()).is_err());
    assert_eq!(gold(&mut conn, t.aria_actor), before);
    let grants: i64 = world_reward_grants::table
        .filter(world_reward_grants::world_id.eq(t.world_id))
        .count()
        .get_result(&mut conn)
        .expect("count");
    assert_eq!(grants, 0);

    // No stat modifiers (Q4 A): a unit the system does not declare is refused.
    d.actor_ids = vec![t.aria_actor];
    d.unit = Some("strength".into());
    assert!(grant(&mut conn, &units(), t.gm, d.clone()).is_err());
    // An advancement unit is not a currency.
    d.unit = Some("xp".into());
    assert!(grant(&mut conn, &units(), t.gm, d).is_err());
}
