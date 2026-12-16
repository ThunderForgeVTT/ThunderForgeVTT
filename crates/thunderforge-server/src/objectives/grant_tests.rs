//! Spec 106 US4, below the API: a grant applies and records in one step, a
//! planned reward is granted once, revoking takes back what is still there.

use sqlx::PgConnection;
use uuid::Uuid;

use super::{GrantDraft, Share, grant_pg, revoke_pg, split};
use crate::combat::fixtures::FightTable;
use crate::combat::fixtures::pg::table;
use crate::objectives::manifest::{SystemRewards, rewards_for_system};
use crate::objectives::rewards::{self, Kind, RewardDraft};
use crate::objectives::store::{self, ObjectiveDraft};
use crate::test_support::pg::{insert_test_item, test_db};
use crate::test_support::test_app_state;

fn units() -> SystemRewards {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/systems");
    (*rewards_for_system(dir, "dnd5e")).clone()
}

async fn setup() -> (sqlx::pool::PoolConnection<sqlx::Postgres>, FightTable, Uuid) {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut test_db());
    let o = store::create_pg(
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
    (conn, t, o)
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

async fn gold(conn: &mut PgConnection, actor: Uuid) -> i64 {
    let data: Option<serde_json::Value> = sqlx::query_scalar!(
        "SELECT resource_data FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor
    )
    .fetch_one(conn)
    .await
    .expect("sheet");
    data.and_then(|d| d.pointer("/coins/gp").and_then(|v| v.as_i64()))
        .unwrap_or(0)
}

async fn held(conn: &mut PgConnection, actor: Uuid, item: Uuid) -> i32 {
    sqlx::query_scalar!(
        "SELECT quantity FROM world_actor_inventory WHERE actor_id = $1 AND item_id = $2 LIMIT 1",
        actor,
        item
    )
    .fetch_optional(conn)
    .await
    .expect("inventory")
    .unwrap_or(0)
}

#[test]
fn a_shared_amount_splits_with_the_remainder_to_the_first_listed() {
    assert_eq!(split(100, 3, Share::Shared), vec![34, 33, 33]);
    assert_eq!(split(5, 2, Share::Each), vec![5, 5]);
    assert_eq!(split(2, 3, Share::Shared), vec![1, 1, 0]);
}

#[tokio::test]
async fn currency_lands_on_the_sheet_with_the_grant_and_comes_back_off_it() {
    let (mut conn, t, o) = setup().await;
    let before = (
        gold(&mut conn, t.aria_actor).await,
        gold(&mut conn, t.ogre_actor).await,
    );

    let mut d = draft(&t, o, Kind::Currency, vec![t.aria_actor, t.ogre_actor]);
    d.amount = Some(101);
    d.unit = Some("gp".into());
    d.share = Share::Shared;
    let granted = grant_pg(&mut conn, &units(), t.gm, d).await.expect("grant");
    assert_eq!(
        granted
            .receipts
            .iter()
            .map(|r| r.amount)
            .collect::<Vec<_>>(),
        vec![51, 50]
    );
    assert_eq!(gold(&mut conn, t.aria_actor).await, before.0 + 51);
    assert_eq!(gold(&mut conn, t.ogre_actor).await, before.1 + 50);
    assert_eq!(granted.grant.unit_label.as_deref(), Some("Gold pieces"));

    let logged: Vec<String> = sqlx::query_scalar!(
        "SELECT action FROM world_objective_log WHERE grant_id = $1",
        granted.grant.id
    )
    .fetch_all(&mut *conn)
    .await
    .expect("log");
    assert_eq!(logged, vec!["granted"]);

    let back = revoke_pg(&mut conn, &units(), t.gm, granted.grant.id)
        .await
        .expect("revoke");
    assert!(back.grant.revoked_at.is_some());
    assert_eq!(gold(&mut conn, t.aria_actor).await, before.0);
    assert!(back.receipts.iter().all(|r| r.shortfall == 0));
    assert!(
        revoke_pg(&mut conn, &units(), t.gm, granted.grant.id)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_item_given_away_since_is_named_as_what_could_not_be_taken_back() {
    let (mut conn, t, o) = setup().await;
    let ring = insert_test_item(&mut test_db(), t.world_id, t.gm);

    let mut d = draft(&t, o, Kind::Item, vec![t.aria_actor]);
    d.item_id = Some(ring);
    d.amount = Some(2);
    let granted = grant_pg(&mut conn, &units(), t.gm, d).await.expect("grant");
    assert_eq!(held(&mut conn, t.aria_actor, ring).await, 2);
    let reasons: Vec<String> = sqlx::query_scalar!(
        "SELECT reason FROM world_inventory_movements WHERE grant_id = $1",
        granted.grant.id
    )
    .fetch_all(&mut *conn)
    .await
    .expect("movements");
    assert_eq!(reasons, vec!["reward"]);

    // One of the two was handed on.
    sqlx::query!(
        "UPDATE world_actor_inventory SET quantity = 1 WHERE actor_id = $1 AND item_id = $2",
        t.aria_actor,
        ring
    )
    .execute(&mut *conn)
    .await
    .expect("give one away");

    let back = revoke_pg(&mut conn, &units(), t.gm, granted.grant.id)
        .await
        .expect("revoke");
    assert_eq!(held(&mut conn, t.aria_actor, ring).await, 0);
    assert_eq!(back.receipts[0].taken_back, 1);
    assert_eq!(back.receipts[0].shortfall, 1);
    let detail: Option<String> = sqlx::query_scalar!(
        "SELECT detail FROM world_objective_log WHERE grant_id = $1 AND action = 'revoked' LIMIT 1",
        granted.grant.id
    )
    .fetch_one(&mut *conn)
    .await
    .expect("revoked step");
    assert!(
        detail
            .unwrap_or_default()
            .contains("could not take back 1 of 2 from Aria")
    );
}

#[tokio::test]
async fn a_planned_reward_is_granted_once_and_the_refusal_names_who_has_it() {
    let (mut conn, t, o) = setup().await;
    let planned = rewards::add_pg(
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
    .await
    .expect("plan");

    let mut d = draft(&t, o, Kind::Text, vec![t.aria_actor]);
    d.planned_reward_id = Some(planned);
    d.kind = None;
    let first = grant_pg(&mut conn, &units(), t.gm, d.clone())
        .await
        .expect("first grant");
    assert_eq!(first.grant.kind, "boon");
    assert_eq!(first.grant.title.as_deref(), Some("The abbot's favour"));
    let again = grant_pg(&mut conn, &units(), t.gm, d.clone())
        .await
        .unwrap_err()
        .0;
    assert!(again.contains("already granted, to Aria"), "{again}");

    revoke_pg(&mut conn, &units(), t.gm, first.grant.id)
        .await
        .expect("revoke");
    grant_pg(&mut conn, &units(), t.gm, d)
        .await
        .expect("granted again once taken back");
}

#[tokio::test]
async fn a_failure_on_one_recipient_records_nothing_for_any() {
    let (mut conn, t, o) = setup().await;
    let before = gold(&mut conn, t.aria_actor).await;

    let mut d = draft(&t, o, Kind::Currency, vec![t.aria_actor, Uuid::now_v7()]);
    d.amount = Some(10);
    d.unit = Some("gp".into());
    assert!(
        grant_pg(&mut conn, &units(), t.gm, d.clone())
            .await
            .is_err()
    );
    assert_eq!(gold(&mut conn, t.aria_actor).await, before);
    let grants: i64 = sqlx::query_scalar!(
        "SELECT COUNT(*) AS \"n!\" FROM world_reward_grants WHERE world_id = $1",
        t.world_id
    )
    .fetch_one(&mut *conn)
    .await
    .expect("count");
    assert_eq!(grants, 0);

    // No stat modifiers (Q4 A): a unit the system does not declare is refused.
    d.actor_ids = vec![t.aria_actor];
    d.unit = Some("strength".into());
    assert!(
        grant_pg(&mut conn, &units(), t.gm, d.clone())
            .await
            .is_err()
    );
    // An advancement unit is not a currency.
    d.unit = Some("xp".into());
    assert!(grant_pg(&mut conn, &units(), t.gm, d).await.is_err());
}
