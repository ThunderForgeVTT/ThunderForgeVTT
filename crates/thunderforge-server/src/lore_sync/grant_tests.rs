//! Each check, and the attack it rules out.

use super::*;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::test_app_state;

fn setup() -> (crate::AppState, Uuid, Uuid) {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    (state, world, owner)
}

#[tokio::test]
async fn a_hand_off_can_be_completed_once() {
    let (state, world, owner) = setup();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    let token = begin(
        &mut conn,
        world,
        owner,
        Some("/world/x/settings/connections#lore-repository"),
    )
    .await
    .expect("begun");
    let claim = consume(&mut conn, &token, owner).await.expect("consumed");

    assert_eq!(claim.world_id, world);
    assert_eq!(
        claim.return_to.as_deref(),
        Some("/world/x/settings/connections#lore-repository")
    );
}

/// Without single use, a captured callback URL replays and rebinds a world
/// after the fact.
#[tokio::test]
async fn a_hand_off_cannot_be_replayed() {
    let (state, world, owner) = setup();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    let token = begin(&mut conn, world, owner, None).await.expect("begun");
    consume(&mut conn, &token, owner).await.expect("first");

    assert_eq!(
        consume(&mut conn, &token, owner).await,
        Err(GrantRefused::NotValid)
    );
}

/// Anyone who obtains a state could otherwise complete someone else's
/// connection, binding a repository they control to a world they do not own.
#[tokio::test]
async fn another_user_cannot_complete_someone_elses_hand_off() {
    let (state, world, owner) = setup();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");
    let stranger = insert_test_user(&mut test_db());

    let token = begin(&mut conn, world, owner, None).await.expect("begun");

    assert_eq!(
        consume(&mut conn, &token, stranger).await,
        Err(GrantRefused::NotYours)
    );
}

/// **And the session must survive that attempt.** A failed check that burned
/// the session would let anyone who guesses one wrong state invalidate a
/// legitimate user's in-flight connection — denial of service through the
/// front door.
#[tokio::test]
async fn a_failed_attempt_does_not_burn_the_session() {
    let (state, world, owner) = setup();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");
    let stranger = insert_test_user(&mut test_db());

    let token = begin(&mut conn, world, owner, None).await.expect("begun");
    let _ = consume(&mut conn, &token, stranger).await;

    assert!(
        consume(&mut conn, &token, owner).await.is_ok(),
        "a stranger's failed attempt destroyed a legitimate hand-off",
    );
}

/// An abandoned session that stays valid is an attack surface that grows on
/// its own.
#[tokio::test]
async fn an_expired_hand_off_is_refused() {
    let (state, world, owner) = setup();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    let token = begin(&mut conn, world, owner, None).await.expect("begun");
    sqlx::query!(
        "UPDATE lore_sync_grant_sessions SET expires_at = $1 WHERE state = $2",
        (Utc::now() - Duration::hours(1)).naive_utc(),
        token,
    )
    .execute(&mut *conn)
    .await
    .expect("age it");

    assert_eq!(
        consume(&mut conn, &token, owner).await,
        Err(GrantRefused::NotValid)
    );
}

#[tokio::test]
async fn a_state_that_never_existed_is_refused() {
    let (state, _world, owner) = setup();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    assert_eq!(
        consume(&mut conn, "not-a-state-anyone-issued", owner).await,
        Err(GrantRefused::NotValid),
    );
}

/// The state must not front-load a timestamp: it is the only thing between a
/// callback and a world, and a v7 would narrow a guess and leak when the flow
/// began (ADR-049).
#[tokio::test]
async fn the_state_carries_no_timestamp() {
    let (state, world, owner) = setup();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    let token = begin(&mut conn, world, owner, None).await.expect("begun");
    let parsed = Uuid::parse_str(&token).expect("a uuid");

    assert_eq!(
        parsed.get_version_num(),
        4,
        "the grant state leaks its creation time"
    );
}
