//! Spec 041 US4 (T038): what removal costs, and who is refused it.

use chrono::Utc;
use uuid::Uuid;

use super::*;
use crate::test_support::pg::{insert_test_user, test_db};
use crate::test_support::test_app_state;

async fn enrol_with_codes(state: &crate::state::AppState, user_id: Uuid) {
    sqlx::query!(
        "UPDATE users SET
             two_factor_enabled = true,
             two_factor_secret_encrypted = $1,
             two_factor_confirmed_at = $2,
             two_factor_pending_secret_encrypted = $3,
             two_factor_pending_started_at = $4
         WHERE id = $5",
        Some("ciphertext".to_string()),
        Some(Utc::now().naive_utc()),
        // A half-started enrolment sitting alongside a live factor. Left
        // here on purpose: it is the thing that must not survive removal.
        Some("pending".to_string()),
        Some(Utc::now().naive_utc()),
        user_id,
    )
    .execute(&state.pg)
    .await
    .expect("enrolled");

    for i in 0..3 {
        sqlx::query!(
            "INSERT INTO user_recovery_codes (id, user_id, code_hash, used_at, created_at)
             VALUES ($1, $2, $3, NULL, $4)",
            Uuid::now_v7(),
            user_id,
            format!("$argon2id$not-a-real-hash-{i}"),
            Utc::now().naive_utc(),
        )
        .execute(&state.pg)
        .await
        .expect("codes issued");
    }
}

async fn factor_state(
    state: &crate::state::AppState,
    user_id: Uuid,
) -> (bool, Option<String>, Option<String>, i64) {
    let row = sqlx::query!(
        "SELECT two_factor_enabled, two_factor_secret_encrypted,
                two_factor_pending_secret_encrypted
         FROM users WHERE id = $1",
        user_id,
    )
    .fetch_one(&state.pg)
    .await
    .expect("read the account");
    let codes = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM user_recovery_codes WHERE user_id = $1"#,
        user_id,
    )
    .fetch_one(&state.pg)
    .await
    .expect("count codes");
    (
        row.two_factor_enabled,
        row.two_factor_secret_encrypted,
        row.two_factor_pending_secret_encrypted,
        codes,
    )
}

/// FR-027, FR-019, FR-023 — the three refusals, exhaustively, and the one case
/// that is allowed.
///
/// Stated as a table rather than three tests because the interesting property
/// is that these four rows are *all* the rows: a fourth reason appearing would
/// be a policy nobody wrote down.
#[test]
fn who_may_turn_it_off_and_who_is_told_why_not() {
    // (is_admin, instance_required, admin_required) -> refusal
    let cases = [
        ((false, false, false), None),
        ((false, false, true), Some(DisableRefusal::AdminRequired)),
        ((false, true, false), Some(DisableRefusal::InstancePolicy)),
        ((false, true, true), Some(DisableRefusal::InstancePolicy)),
        ((true, false, false), Some(DisableRefusal::AdminRole)),
        ((true, true, true), Some(DisableRefusal::AdminRole)),
    ];
    for ((is_admin, instance, admin_required), expected) in cases {
        assert_eq!(
            refusal_for(is_admin, instance, admin_required),
            expected,
            "is_admin={is_admin} instance={instance} admin_required={admin_required}"
        );
    }
}

/// The ordering is load-bearing, not incidental.
///
/// An administrator under an instance-wide policy is told about the *role*,
/// because that is the thing they can act on: they would go hunting for a
/// setting otherwise, and the setting would not help.
#[test]
fn an_administrator_is_told_about_the_role_rather_than_the_policy() {
    assert_eq!(
        refusal_for(true, true, true),
        Some(DisableRefusal::AdminRole)
    );
}

/// Every refusal names something the caller can do about it.
///
/// This route is the one place a refusal may be specific: by the time it is
/// reached the caller has proved the password *and* possession of the factor,
/// so there is no attacker left to keep in the dark.
#[test]
fn every_refusal_says_what_to_do_about_it() {
    for refusal in [
        DisableRefusal::AdminRole,
        DisableRefusal::InstancePolicy,
        DisableRefusal::AdminRequired,
    ] {
        let message = refusal.message();
        assert!(message.len() > 40, "{refusal:?}: {message}");
        assert!(
            message.contains("administrator") || message.contains("instance"),
            "{refusal:?} does not name who requires it: {message}"
        );
    }
}

/// FR-014, against the database: the factor, its pending enrolment and every
/// recovery code go together.
///
/// The recovery codes are the half worth writing a test for. A factor cleared
/// while its codes survive is an account that can still be admitted by a
/// credential nothing now protects — and the codes live in a different table,
/// which is exactly how that gets forgotten.
/// FR-012, the price itself: **the password alone is not enough.**
///
/// This is the requirement the whole route exists for. A session proves the
/// password was held at sign-in — possibly days ago, on a machine that has
/// since changed hands — and this is the one action that makes every future
/// sign-in cheaper, so it costs possession as well.
///
/// Driven through `verify_second_factor_proof`, which is the shared "prove you
/// still hold it" used by removal and by regeneration alike. A request
/// carrying neither proof is refused before anything is verified, and so is
/// one carrying both — two chances counted as one attempt.
#[tokio::test]
async fn possession_is_not_optional_and_is_not_doubled() {
    let state = test_app_state();
    let user_id = insert_test_user(&mut test_db());
    enrol_with_codes(&state, user_id).await;

    let neither =
        super::super::recovery::verify_second_factor_proof(&state, user_id, None, None).await;
    assert!(
        neither.is_err(),
        "the password alone must not turn a second factor off (FR-012)",
    );
    assert!(
        neither
            .as_ref()
            .err()
            .is_some_and(|message| message.starts_with("Provide exactly one")),
        "and it is refused for its shape, before anything is verified: {neither:?}",
    );

    let both = super::super::recovery::verify_second_factor_proof(
        &state,
        user_id,
        Some("000000"),
        Some("AAAA-BBBB"),
    )
    .await;
    assert!(
        both.is_err(),
        "offering both proofs is asking for two chances counted as one attempt",
    );
}

#[tokio::test]
async fn removal_takes_the_secret_the_pending_enrolment_and_every_recovery_code() {
    let state = test_app_state();
    let user_id = insert_test_user(&mut test_db());

    enrol_with_codes(&state, user_id).await;
    let before = factor_state(&state, user_id).await;
    assert_eq!(
        before,
        (
            true,
            Some("ciphertext".to_string()),
            Some("pending".to_string()),
            3
        ),
        "the fixture did not set up an enrolled account, so this would prove nothing"
    );

    let mut conn = crate::test_support::own_connection().await.expect("conn");
    clear_second_factor(
        &mut conn,
        user_id,
        Some(user_id),
        super::super::events::event_type::REMOVED,
    )
    .await
    .expect("cleared");

    assert_eq!(factor_state(&state, user_id).await, (false, None, None, 0));
}

/// Idempotent: clearing an account that has nothing is not an error.
#[tokio::test]
async fn clearing_an_account_with_no_factor_is_not_an_error() {
    let state = test_app_state();
    let user_id = insert_test_user(&mut test_db());
    let mut conn = crate::test_support::own_connection().await.expect("conn");

    clear_second_factor(
        &mut conn,
        user_id,
        Some(user_id),
        super::super::events::event_type::REMOVED,
    )
    .await
    .expect("cleared");
    drop(conn);
    assert_eq!(factor_state(&state, user_id).await, (false, None, None, 0));
}

/// One account's removal does not reach another's.
///
/// `delete_recovery_codes` deletes by `user_id`; a missing filter there
/// would empty the table for everybody, and every other test in this file
/// would still pass.
#[tokio::test]
async fn removal_reaches_only_the_account_that_asked() {
    let state = test_app_state();
    let mut db = test_db();
    let mine = insert_test_user(&mut db);
    let theirs = insert_test_user(&mut db);

    enrol_with_codes(&state, mine).await;
    enrol_with_codes(&state, theirs).await;

    let mut conn = crate::test_support::own_connection().await.expect("conn");
    clear_second_factor(
        &mut conn,
        mine,
        Some(mine),
        super::super::events::event_type::REMOVED,
    )
    .await
    .expect("cleared");
    drop(conn);

    assert_eq!(factor_state(&state, mine).await, (false, None, None, 0));
    assert_eq!(
        factor_state(&state, theirs).await,
        (
            true,
            Some("ciphertext".to_string()),
            Some("pending".to_string()),
            3
        ),
        "another account's factor and codes were taken with it"
    );
}
