//! FR-038, FR-041a and FR-030, asserted against real rows.
//!
//! Selection is the whole of what this module decides, and each exclusion is a
//! promise the product makes rather than an implementation detail.

use uuid::Uuid;

use super::*;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::test_app_state;

/// One connection row: its world, owner, state and whether the notice was
/// acknowledged; everything else as a fresh connection has it.
struct Row {
    world_id: Uuid,
    owner: Uuid,
    state: &'static str,
    acknowledged: bool,
}

fn row(world_id: Uuid, owner: Uuid, state: &'static str, acknowledged: bool) -> Row {
    Row {
        world_id,
        owner,
        state,
        acknowledged,
    }
}

async fn insert(conn: &mut sqlx::PgConnection, r: &Row) -> Uuid {
    let id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO lore_repository_connections
             (id, world_id, host_kind, installation_ref, repository_ref, branch, directory,
              incoming_enabled, notice_acknowledged_at, state, created_by, updated_by,
              created_at, updated_at)
         VALUES ($1, $2, 'test', 'inst', $3, 'main', 'lore', false, $4, $5, $6, $6, $7, $7)",
        id,
        r.world_id,
        format!("owner/{}", Uuid::now_v7()),
        r.acknowledged.then_some(now),
        r.state,
        r.owner,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("insert connection");
    id
}

async fn insert_run(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
    started_at: chrono::NaiveDateTime,
    outcome: Option<&str>,
    attempt: i32,
) {
    sqlx::query!(
        "INSERT INTO lore_sync_runs (id, connection_id, started_at, outcome, attempt)
         VALUES ($1, $2, $3, $4, $5)",
        Uuid::now_v7(),
        connection_id,
        started_at,
        outcome,
        attempt,
    )
    .execute(&mut *conn)
    .await
    .expect("insert run");
}

async fn fresh() -> (
    crate::AppState,
    sqlx::pool::PoolConnection<sqlx::Postgres>,
    Uuid,
    Uuid,
) {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let conn = crate::db::acquire(&state.pg).await.expect("a connection");
    (state, conn, world, owner)
}

async fn is_due(conn: &mut sqlx::PgConnection, id: Uuid) -> bool {
    due_now(conn, chrono::Utc::now().naive_utc())
        .await
        .expect("selection")
        .iter()
        .any(|d| d.connection_id == id)
}

/// **FR-038.** The acknowledgement is a gate, not a display preference. A
/// world whose Game Master has not agreed to what leaving the platform means
/// must not have left it.
#[tokio::test]
async fn an_unacknowledged_connection_never_runs() {
    let (_state, mut conn, world, owner) = fresh().await;
    let id = insert(&mut conn, &row(world, owner, "never_configured", false)).await;

    assert!(
        !is_due(&mut conn, id).await,
        "a world synchronised without consent"
    );
}

#[tokio::test]
async fn an_acknowledged_connection_that_has_never_run_goes_first() {
    let (_state, mut conn, world, owner) = fresh().await;
    let id = insert(&mut conn, &row(world, owner, "working", true)).await;

    assert!(is_due(&mut conn, id).await);
}

/// **FR-041a.** Deactivation is an enforcement action, and a pass that resumed
/// one would undo a decision the platform made deliberately.
#[tokio::test]
async fn a_deactivated_connection_never_runs() {
    let (_state, mut conn, world, owner) = fresh().await;
    let id = insert(&mut conn, &row(world, owner, "deactivated", true)).await;

    assert!(
        !is_due(&mut conn, id).await,
        "an enforcement action was undone"
    );
}

/// Two passes over one connection would have two processes writing one working
/// clone.
#[tokio::test]
async fn a_connection_with_a_run_still_in_flight_is_not_started_again() {
    let (_state, mut conn, world, owner) = fresh().await;
    let id = insert(&mut conn, &row(world, owner, "working", true)).await;
    insert_run(&mut conn, id, chrono::Utc::now().naive_utc(), None, 1).await;

    assert!(!is_due(&mut conn, id).await);
}

/// **FR-030.** Selecting a connection that just failed would hammer a host
/// already telling us it is unhappy.
#[tokio::test]
async fn a_recently_failed_connection_waits_before_retrying() {
    let (_state, mut conn, world, owner) = fresh().await;
    let id = insert(&mut conn, &row(world, owner, "needs_attention", true)).await;
    insert_run(
        &mut conn,
        id,
        chrono::Utc::now().naive_utc(),
        Some("failed"),
        1,
    )
    .await;

    assert!(
        !is_due(&mut conn, id).await,
        "a failure was retried immediately"
    );
}

#[tokio::test]
async fn a_connection_whose_backoff_has_elapsed_runs_again() {
    let (_state, mut conn, world, owner) = fresh().await;
    let id = insert(&mut conn, &row(world, owner, "needs_attention", true)).await;
    let long_ago = chrono::Utc::now().naive_utc() - chrono::Duration::hours(4);
    insert_run(&mut conn, id, long_ago, Some("failed"), 3).await;

    assert!(
        is_due(&mut conn, id).await,
        "a recovered connection never retried"
    );
}

#[tokio::test]
async fn a_succeeded_run_does_not_hold_the_next_pass_back() {
    let (_state, mut conn, world, owner) = fresh().await;
    let id = insert(&mut conn, &row(world, owner, "working", true)).await;
    insert_run(
        &mut conn,
        id,
        chrono::Utc::now().naive_utc(),
        Some("succeeded"),
        1,
    )
    .await;

    assert!(is_due(&mut conn, id).await);
}

/// The intervals lengthen and then stop lengthening. A schedule that grew
/// forever would eventually never retry, which is indistinguishable from
/// giving up without saying so.
#[test]
fn the_backoff_lengthens_and_then_settles() {
    let t0 = chrono::Utc::now().naive_utc();
    let gap = |attempt| (next_attempt_after(t0, attempt) - t0).num_seconds();

    assert_eq!(gap(1), 30);
    assert!(gap(2) > gap(1));
    assert!(gap(5) > gap(3));
    assert_eq!(gap(9), 3600);
    assert_eq!(gap(50), 3600, "the schedule grew without bound");
    // A nonsensical attempt count must not panic or produce a negative wait.
    assert_eq!(gap(0), 30);
    assert_eq!(gap(-3), 30);
}
