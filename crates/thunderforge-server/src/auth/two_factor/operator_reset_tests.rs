//! Spec 041 FR-024/FR-025: the reset, and what it leaves behind.
//!
//! The handler needs an admin cookie, so these drive `clear_second_factor`
//! with the operator event type — the part that is this feature's own, rather
//! than re-testing `verify_admin_request`, which has its own tests and guards
//! every other admin route the same way.

use chrono::Utc;
use sqlx::PgConnection;
use uuid::Uuid;

use super::super::disable::clear_second_factor;
use super::super::events::{self, event_type};
use crate::test_support::pg::{insert_test_user, test_db};
use crate::test_support::test_app_state;

async fn enrolled(state: &crate::state::AppState, user_id: Uuid) {
    sqlx::query!(
        "UPDATE users SET
             two_factor_enabled = true,
             two_factor_secret_encrypted = $1,
             two_factor_confirmed_at = $2,
             two_factor_failed_attempts = 3,
             two_factor_locked_until = $3
         WHERE id = $4",
        Some("ciphertext".to_string()),
        Some(Utc::now().naive_utc()),
        // Mid-guess and paused, which is the state somebody is actually in
        // when they give up and ask an operator for help.
        Some(Utc::now().naive_utc() + chrono::Duration::seconds(60)),
        user_id,
    )
    .execute(&state.pg)
    .await
    .expect("enrolled");
}

async fn reset(conn: &mut PgConnection, subject: Uuid, operator: Uuid) {
    clear_second_factor(conn, subject, Some(operator), event_type::RESET_BY_OPERATOR)
        .await
        .expect("reset");
}

async fn enabled_and_secret(conn: &mut PgConnection, user_id: Uuid) -> (bool, Option<String>) {
    let row = sqlx::query!(
        "SELECT two_factor_enabled, two_factor_secret_encrypted FROM users WHERE id = $1",
        user_id,
    )
    .fetch_one(conn)
    .await
    .expect("read");
    (row.two_factor_enabled, row.two_factor_secret_encrypted)
}

async fn count_codes(conn: &mut PgConnection, user_id: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM user_recovery_codes WHERE user_id = $1"#,
        user_id,
    )
    .fetch_one(conn)
    .await
    .expect("count")
}

async fn count_sessions(conn: &mut PgConnection, user_id: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM user_sessions WHERE user_id = $1"#,
        user_id,
    )
    .fetch_one(conn)
    .await
    .expect("count")
}

/// The act itself, and that it is recorded as an operator's rather than the
/// account holder's — which is the entire reason `two_factor_events` has two
/// user columns.
#[tokio::test]
async fn a_reset_clears_the_factor_and_names_the_operator_who_did_it() {
    let state = test_app_state();
    let mut db = test_db();
    let subject = insert_test_user(&mut db);
    let operator = insert_test_user(&mut db);
    enrolled(&state, subject).await;

    let mut conn = state.pg.acquire().await.expect("conn");
    reset(&mut conn, subject, operator).await;
    drop(conn);

    let mut conn = state.pg.acquire().await.expect("conn");
    let (enabled, secret): (bool, Option<String>) = enabled_and_secret(&mut conn, subject).await;
    assert!(!enabled, "the factor is off");
    assert_eq!(secret, None, "and its secret is gone, not merely disabled");
    drop(conn);

    let listed = events::events_for(&state, subject, 50)
        .await
        .expect("listed");
    let reset = listed
        .iter()
        .find(|e| e.event_type == event_type::RESET_BY_OPERATOR)
        .expect("the reset is recorded");
    assert!(
        reset.by_someone_else,
        "an operator's reset must not read as the account holder's own doing",
    );
}

/// A reset that left the cooling-off running would hand somebody back an
/// account they still could not use — the pause was caused by the very
/// situation that led to the reset.
#[tokio::test]
async fn a_reset_clears_the_attempt_counter_and_any_pause() {
    let state = test_app_state();
    let mut db = test_db();
    let subject = insert_test_user(&mut db);
    let operator = insert_test_user(&mut db);
    enrolled(&state, subject).await;

    let mut conn = state.pg.acquire().await.expect("conn");
    reset(&mut conn, subject, operator).await;

    let row = sqlx::query!(
        "SELECT two_factor_failed_attempts, two_factor_locked_until FROM users WHERE id = $1",
        subject,
    )
    .fetch_one(&mut *conn)
    .await
    .expect("read");
    let (attempts, locked): (i32, Option<chrono::NaiveDateTime>) =
        (row.two_factor_failed_attempts, row.two_factor_locked_until);

    assert_eq!(attempts, 0);
    assert_eq!(locked, None, "a reset account is not still serving a pause");
}

/// The codes go too. Leaving them would mean an account with no second factor
/// and ten live credentials that still grant it.
#[tokio::test]
async fn a_reset_takes_the_recovery_codes_with_it() {
    let state = test_app_state();
    let mut db = test_db();
    let subject = insert_test_user(&mut db);
    let operator = insert_test_user(&mut db);
    enrolled(&state, subject).await;

    let mut conn = state.pg.acquire().await.expect("conn");
    for i in 0..3 {
        sqlx::query!(
            "INSERT INTO user_recovery_codes (id, user_id, code_hash, used_at, created_at)
             VALUES ($1, $2, $3, NULL, $4)",
            Uuid::now_v7(),
            subject,
            format!("$argon2id$not-real-{i}"),
            Utc::now().naive_utc(),
        )
        .execute(&mut *conn)
        .await
        .expect("codes issued");
    }

    reset(&mut conn, subject, operator).await;

    let remaining: i64 = count_codes(&mut conn, subject).await;
    assert_eq!(
        remaining, 0,
        "a reset must not leave live credentials that still admit the account",
    );
}

/// One account's reset reaches one account.
#[tokio::test]
async fn a_reset_reaches_only_the_account_it_names() {
    let state = test_app_state();
    let mut db = test_db();
    let subject = insert_test_user(&mut db);
    let bystander = insert_test_user(&mut db);
    let operator = insert_test_user(&mut db);
    enrolled(&state, subject).await;
    enrolled(&state, bystander).await;

    let mut conn = state.pg.acquire().await.expect("conn");
    reset(&mut conn, subject, operator).await;

    let still_on: bool = enabled_and_secret(&mut conn, bystander).await.0;
    assert!(still_on, "a bystander's factor is untouched");
}

/// FR-024 as a property an operator can rely on: doing it twice is doing it
/// once.
///
/// An operator who is not sure whether the reset went through will press it
/// again — that is not a mistake, it is the only information they have — and a
/// route that errored, or that half-cleared on the second pass, would turn a
/// stuck person into a stuck person plus an incident. The account with no
/// factor is already in the state a reset produces, so a reset of it is a
/// no-op that still succeeds.
#[tokio::test]
async fn resetting_an_account_that_holds_no_factor_succeeds_and_changes_nothing() {
    let state = test_app_state();
    let mut db = test_db();
    let subject = insert_test_user(&mut db);
    let operator = insert_test_user(&mut db);
    let mut conn = state.pg.acquire().await.expect("conn");

    let before: (bool, Option<String>) = enabled_and_secret(&mut conn, subject).await;

    for _ in 0..2 {
        clear_second_factor(
            &mut conn,
            subject,
            Some(operator),
            event_type::RESET_BY_OPERATOR,
        )
        .await
        .expect("a reset of an unenrolled account must succeed");
    }

    let after: (bool, Option<String>) = enabled_and_secret(&mut conn, subject).await;

    assert_eq!(
        before, after,
        "resetting an account with nothing to reset must leave it exactly as it was"
    );
}

/// FR-025's other half, and the one that would be a privilege escalation if it
/// were wrong: a reset **issues nothing**.
///
/// An operator who could hand out a working second factor — a secret, a set of
/// recovery codes, a session — could sign in as the account holder, which is
/// precisely the authority this feature exists to keep out of an operator's
/// hands. What a reset leaves behind is an account with no factor, which the
/// person then enrols from their own screen with a secret only they see.
#[tokio::test]
async fn a_reset_issues_no_secret_no_codes_and_no_session() {
    let state = test_app_state();
    let mut db = test_db();
    let subject = insert_test_user(&mut db);
    let operator = insert_test_user(&mut db);
    enrolled(&state, subject).await;

    let mut conn = state.pg.acquire().await.expect("conn");
    let sessions_before: i64 = count_sessions(&mut conn, subject).await;

    reset(&mut conn, subject, operator).await;

    let row = sqlx::query!(
        "SELECT two_factor_enabled, two_factor_secret_encrypted,
                two_factor_pending_secret_encrypted
         FROM users WHERE id = $1",
        subject,
    )
    .fetch_one(&mut *conn)
    .await
    .expect("read");
    let (enabled, secret, pending): (bool, Option<String>, Option<String>) = (
        row.two_factor_enabled,
        row.two_factor_secret_encrypted,
        row.two_factor_pending_secret_encrypted,
    );
    assert!(!enabled, "the account must hold no factor after a reset");
    assert_eq!(secret, None, "a reset must not leave a secret behind");
    assert_eq!(
        pending, None,
        "a reset must not start an enrolment on somebody else's behalf",
    );

    let codes: i64 = count_codes(&mut conn, subject).await;
    assert_eq!(codes, 0, "a reset must issue no recovery codes");

    let sessions_after: i64 = count_sessions(&mut conn, subject).await;
    assert_eq!(
        sessions_after, sessions_before,
        "a reset must sign nobody in",
    );
}
