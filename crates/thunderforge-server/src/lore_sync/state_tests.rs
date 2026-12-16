//! The transitions, and the one that must never happen.

use uuid::Uuid;

use super::*;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::test_app_state;

async fn connected() -> (crate::AppState, Uuid) {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let now = chrono::Utc::now().naive_utc();

    sqlx::query!(
        "INSERT INTO lore_repository_connections
             (id, world_id, host_kind, installation_ref, repository_ref, branch, directory,
              incoming_enabled, notice_acknowledged_at, state, created_by, updated_by,
              created_at, updated_at)
         VALUES ($1, $2, 'test', '1', $3, 'main', 'lore', false, $4, 'working', $5, $5, $4, $4)",
        Uuid::now_v7(),
        world,
        format!("owner/{}", Uuid::now_v7()),
        now,
        owner,
    )
    .execute(&state.pg)
    .await
    .expect("insert connection");

    (state, world)
}

async fn deactivate(state: &crate::AppState, world: Uuid) {
    sqlx::query!(
        "UPDATE lore_repository_connections SET state = 'deactivated' WHERE world_id = $1",
        world
    )
    .execute(&state.pg)
    .await
    .expect("deactivate");
}

#[tokio::test]
async fn a_failure_records_the_remedy_with_the_state() {
    let (state, world) = connected().await;
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    to_needs_attention(&mut conn, world, "Re-grant access at your repository host.")
        .await
        .expect("transition");

    let row = sqlx::query!(
        "SELECT state, state_reason FROM lore_repository_connections WHERE world_id = $1",
        world
    )
    .fetch_one(&mut *conn)
    .await
    .expect("loaded");

    assert_eq!(State::from_db_str(&row.state), State::NeedsAttention);
    assert_eq!(
        row.state_reason.as_deref(),
        Some("Re-grant access at your repository host."),
        "a state that says something is wrong without saying what",
    );
}

#[tokio::test]
async fn recovering_clears_the_reason() {
    let (state, world) = connected().await;
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    to_needs_attention(&mut conn, world, "The host was unreachable.")
        .await
        .expect("failed");
    to_working(&mut conn, world).await.expect("recovered");

    let reason = sqlx::query_scalar!(
        "SELECT state_reason FROM lore_repository_connections WHERE world_id = $1",
        world
    )
    .fetch_one(&mut *conn)
    .await
    .expect("loaded");

    assert_eq!(reason, None, "a stale remedy survived recovery");
}

/// **FR-041a, and the reason this module exists.**
///
/// A pass that ran against a deactivated connection and then marked it healthy
/// would undo an enforcement action through the back door — and it would look
/// like ordinary success in the log, which is the worst way for it to happen.
#[tokio::test]
async fn a_successful_pass_cannot_lift_a_deactivation() {
    let (state, world) = connected().await;
    deactivate(&state, world).await;
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    assert_eq!(
        to_working(&mut conn, world).await,
        Err(Refused::Deactivated)
    );
    assert_eq!(
        current(&mut conn, world).await.expect("loaded"),
        Some(State::Deactivated),
        "the deactivation was lifted",
    );
}

#[tokio::test]
async fn a_failure_cannot_move_a_deactivation_either() {
    let (state, world) = connected().await;
    deactivate(&state, world).await;
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    assert_eq!(
        to_needs_attention(&mut conn, world, "anything").await,
        Err(Refused::Deactivated),
    );
}

/// A build that does not understand what it read must not call a connection
/// healthy on the strength of not understanding it.
#[test]
fn an_unknown_stored_state_resolves_towards_attention() {
    assert_eq!(
        State::from_db_str("something-a-later-migration-added"),
        State::NeedsAttention,
    );
    for s in [
        State::NeverConfigured,
        State::Working,
        State::NeedsAttention,
        State::Deactivated,
    ] {
        assert_eq!(State::from_db_str(s.as_db_str()), s);
    }
}

#[test]
fn only_a_live_connection_admits_a_pass() {
    assert!(State::Working.admits_a_pass());
    assert!(
        State::NeedsAttention.admits_a_pass(),
        "a failure must be retryable"
    );
    assert!(!State::Deactivated.admits_a_pass());
    assert!(!State::NeverConfigured.admits_a_pass());
}
