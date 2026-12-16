//! Spec 051 T009: the gate refuses a paused world and nothing else, and is
//! blind to who is asking.
//!
//! Spec 109: these run the gate's sqlx versions (`*_pg`), inside a
//! transaction that is rolled back, as `test_transaction` was. The fixtures
//! commit on their own connections; the pauses do not.
// `test_lock` is held across the awaits on purpose: it serialises these tests
// against `migration_tests`.
#![allow(clippy::await_holding_lock)]

use sqlx::PgConnection;
use uuid::Uuid;

use super::gate::{
    GateError, PlayPaused, WORLD_PLAY_PAUSED, refuse_if_paused_pg as refuse_if_paused,
    refuse_scene_if_paused_pg as refuse_scene_if_paused,
};
use super::{TriggerDetail, lift_pause_pg as lift_pause, pause_world_pg as pause_world};
use crate::test_support::pg::{
    TestDb, insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};
use crate::test_support::test_app_state;
use crate::world::twins::{actor_in_world, is_dm_of_scene};

const GROUNDS: &str = "Harassment reported at this table; stopping play while it is looked at.";

async fn an_operator(db: &mut TestDb, conn: &mut PgConnection) -> Uuid {
    let id = insert_test_user(db);
    sqlx::query!("UPDATE users SET is_admin = true WHERE id = $1", id)
        .execute(conn)
        .await
        .unwrap();
    id
}

#[tokio::test]
async fn it_refuses_an_active_pause_and_passes_a_lifted_one_or_none() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    let operator = an_operator(&mut db, conn).await;
    let world = insert_test_world(&mut db, operator);
    let neighbour = insert_test_world(&mut db, operator);

    assert_eq!(refuse_if_paused(conn, world).await, Ok(()), "never paused");

    let outcome = pause_world(conn, operator, world, GROUNDS, TriggerDetail::operator())
        .await
        .expect("paused");

    assert_eq!(
        refuse_if_paused(conn, world).await,
        Err(GateError::Paused(PlayPaused {
            world_id: world,
            paused_at: outcome.pause.paused_at,
        }))
    );
    assert_eq!(
        refuse_if_paused(conn, neighbour).await,
        Ok(()),
        "another world is untouched"
    );

    lift_pause(
        conn,
        operator,
        outcome.pause.id,
        "Looked at; nothing further.",
    )
    .await
    .expect("lifted");
    assert_eq!(refuse_if_paused(conn, world).await, Ok(()), "lifted");
}

#[tokio::test]
async fn the_scene_variant_resolves_the_scenes_world() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    let operator = an_operator(&mut db, conn).await;
    let world = insert_test_world(&mut db, operator);
    let scene = insert_test_scene(&mut db, world, operator);
    let neighbour = insert_test_world(&mut db, operator);
    let neighbour_scene = insert_test_scene(&mut db, neighbour, operator);

    assert_eq!(refuse_scene_if_paused(conn, scene).await, Ok(()));

    pause_world(conn, operator, world, GROUNDS, TriggerDetail::operator())
        .await
        .unwrap();

    assert!(matches!(
        refuse_scene_if_paused(conn, scene).await,
        Err(GateError::Paused(PlayPaused { world_id, .. })) if world_id == world
    ));
    assert_eq!(refuse_scene_if_paused(conn, neighbour_scene).await, Ok(()));
    assert_eq!(
        refuse_scene_if_paused(conn, Uuid::now_v7()).await,
        Ok(()),
        "no such scene is the resolver's to say, not the gate's"
    );
}

/// ADR-100 decision 2. The site-admin short-circuit lets this operator
/// through every role check in the world — the assertions below show that it
/// does — and the gate refuses them anyway.
#[tokio::test]
async fn it_refuses_a_site_admin_who_is_a_member() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    let operator = an_operator(&mut db, conn).await;
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let scene = insert_test_scene(&mut db, world, owner);
    insert_test_world_member(&mut db, world, operator, "Player");

    pause_world(conn, operator, world, GROUNDS, TriggerDetail::operator())
        .await
        .unwrap();

    assert!(
        actor_in_world(conn, operator, true, world)
            .await
            .is_site_admin
    );
    assert!(is_dm_of_scene(conn, operator, true, scene).await.unwrap());

    assert!(matches!(
        refuse_if_paused(conn, world).await,
        Err(GateError::Paused(_))
    ));
    assert!(matches!(
        refuse_scene_if_paused(conn, scene).await,
        Err(GateError::Paused(_))
    ));
}

/// FR-011: the refusal a member sees says *that and when*, and not why or who.
#[tokio::test]
async fn the_error_carries_no_grounds() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    let operator = an_operator(&mut db, conn).await;
    let world = insert_test_world(&mut db, operator);
    let outcome = pause_world(conn, operator, world, GROUNDS, TriggerDetail::operator())
        .await
        .unwrap();

    let error: async_graphql::Error = refuse_if_paused(conn, world).await.unwrap_err().into();
    assert_eq!(
        error.message,
        "Play in this world has been paused by an operator."
    );

    let extensions = serde_json::to_value(error.extensions.as_ref().expect("extensions"))
        .expect("extensions serialise");
    assert_eq!(extensions["code"], WORLD_PLAY_PAUSED);
    assert_eq!(extensions["worldId"], world.to_string());
    assert_eq!(
        extensions["pausedAt"],
        outcome.pause.paused_at.and_utc().to_rfc3339()
    );
    let keys: Vec<&String> = extensions.as_object().unwrap().keys().collect();
    assert_eq!(
        keys.len(),
        3,
        "nothing but code, worldId and pausedAt: {keys:?}"
    );

    let whole = format!("{} {extensions}", error.message);
    let operator_name = outcome.pause.paused_by_name;
    for secret in [GROUNDS, "Harassment", operator_name.as_str()] {
        assert!(
            !whole.contains(secret),
            "the refusal leaks {secret:?}: {whole}"
        );
    }
}

/// A refusal that crossed a sqlx-typed function keeps its code (spec 109).
#[test]
fn a_refusal_carried_through_sqlx_keeps_its_code() {
    let paused = PlayPaused {
        world_id: Uuid::now_v7(),
        paused_at: chrono::Utc::now().naive_utc(),
    };
    let through: sqlx::Error = GateError::Paused(paused).into();
    assert_eq!(
        super::gate::carried_pg(&through),
        Some(GateError::Paused(paused))
    );

    let error = super::gate::refusal_or_pg(through, "Failed to delete wall");
    let extensions = serde_json::to_value(error.extensions.as_ref().expect("extensions"))
        .expect("extensions serialise");
    assert_eq!(extensions["code"], WORLD_PLAY_PAUSED);

    let plain = super::gate::refusal_or_pg(sqlx::Error::RowNotFound, "Failed to delete wall");
    assert_eq!(plain.message, "Failed to delete wall");
    assert!(plain.extensions.is_none());
}

/// The Diesel original, kept until Phase 5 for the areas not yet converted.
#[test]
fn a_refusal_carried_through_diesel_keeps_its_code() {
    let paused = PlayPaused {
        world_id: Uuid::now_v7(),
        paused_at: chrono::Utc::now().naive_utc(),
    };
    let through: diesel::result::Error = GateError::Paused(paused).into();
    assert_eq!(
        super::gate::carried(&through),
        Some(GateError::Paused(paused))
    );

    let error = super::gate::refusal_or(through, "Failed to delete wall");
    let extensions = serde_json::to_value(error.extensions.as_ref().expect("extensions"))
        .expect("extensions serialise");
    assert_eq!(extensions["code"], WORLD_PLAY_PAUSED);

    let plain = super::gate::refusal_or(diesel::result::Error::NotFound, "Failed to delete wall");
    assert_eq!(plain.message, "Failed to delete wall");
    assert!(plain.extensions.is_none());
}
