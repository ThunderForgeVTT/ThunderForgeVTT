//! Spec 124 T004, T032: refusals are recorded without their target, and a
//! person past the limit is held off connection paths.

use chrono::{Duration, Utc};

use super::*;
use crate::test_support::pg::{insert_test_user, test_db};
use crate::test_support::test_app_state;

async fn rows(conn: &mut PgConnection, user: Uuid) -> Vec<(String, String)> {
    sqlx::query!(
        "SELECT kind, path FROM connection_refusals WHERE user_id = $1 ORDER BY id",
        user
    )
    .fetch_all(conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.kind, r.path))
    .collect()
}

#[tokio::test]
async fn a_refusal_records_who_kind_and_path_and_no_target() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let user = insert_test_user(&mut test_db());
    record(
        &mut conn,
        Some(user),
        Kind::LocalAi,
        "graphql.imageGenerationJob",
    )
    .await
    .unwrap();
    assert_eq!(
        rows(&mut conn, user).await,
        vec![(
            "local_ai".to_owned(),
            "graphql.imageGenerationJob".to_owned()
        )]
    );
    // The table has no column a target could go in.
    let columns: Vec<String> = sqlx::query_scalar!(
        r#"SELECT column_name AS "c!" FROM information_schema.columns
           WHERE table_name = 'connection_refusals' ORDER BY ordinal_position"#
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert_eq!(columns, ["id", "user_id", "kind", "path", "at"]);
    // Nobody: a worker key that names no one.
    record(&mut conn, None, Kind::LocalAi, "worker.claim")
        .await
        .unwrap();
}

#[tokio::test]
async fn the_thirty_first_refusal_in_ten_minutes_is_over_the_limit() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let user = insert_test_user(&mut test_db());
    for _ in 0..(LIMIT - 1) {
        record(&mut conn, Some(user), Kind::Assistant, "mcp.reach")
            .await
            .unwrap();
    }
    assert!(!over_limit(&mut conn, user, Utc::now()).await.unwrap());
    assert!(admit(&mut conn, user).await.unwrap().is_ok());
    record(
        &mut conn,
        Some(user),
        Kind::DndBeyond,
        "graphql.dndBeyondImportJob",
    )
    .await
    .unwrap();
    assert!(over_limit(&mut conn, user, Utc::now()).await.unwrap());
    let refused = admit(&mut conn, user).await.unwrap().unwrap_err();
    assert_eq!(refused.message, RATE_LIMITED_MESSAGE);
    // Another person is not held by it.
    let other = insert_test_user(&mut test_db());
    assert!(!over_limit(&mut conn, other, Utc::now()).await.unwrap());
}

#[tokio::test]
async fn a_refusal_older_than_the_window_does_not_count_and_the_sweep_keeps_ninety_days() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let user = insert_test_user(&mut test_db());
    for _ in 0..LIMIT {
        record(&mut conn, Some(user), Kind::LocalAi, "worker.progress")
            .await
            .unwrap();
    }
    sqlx::query!(
        "UPDATE connection_refusals SET at = now() - interval '11 minutes' WHERE user_id = $1",
        user
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    assert!(!over_limit(&mut conn, user, Utc::now()).await.unwrap());

    sqlx::query!(
        "UPDATE connection_refusals SET at = now() - interval '91 days'
         WHERE id = (SELECT id FROM connection_refusals WHERE user_id = $1 LIMIT 1)",
        user
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    assert!(prune(&mut conn, Utc::now()).await.unwrap() >= 1);
    assert_eq!(rows(&mut conn, user).await.len() as i64, LIMIT - 1);
}

#[tokio::test]
async fn the_operators_count_shows_kind_path_and_day_only() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let user = insert_test_user(&mut test_db());
    let since = Utc::now() - Duration::seconds(1);
    record(
        &mut conn,
        Some(user),
        Kind::Assistant,
        "mcp.test_count_only",
    )
    .await
    .unwrap();
    let counts = counts(&mut conn, since).await.unwrap();
    let mine = counts
        .iter()
        .find(|c| c.path == "mcp.test_count_only")
        .expect("counted");
    assert_eq!(mine.kind, "assistant");
    assert!(mine.count >= 1);
}

// ── Spec 125 T013 (research D3, contract R3/R4) ─────────────────────────

#[tokio::test]
async fn share_rule_refusals_do_not_count_toward_the_limit() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let user = insert_test_user(&mut test_db());
    for path in ["share.cap", "share.paused", "share.target"]
        .iter()
        .cycle()
        .take(LIMIT as usize + 1)
    {
        record(&mut conn, Some(user), Kind::LocalAi, path)
            .await
            .unwrap();
    }
    // Each one is audited…
    assert_eq!(rows(&mut conn, user).await.len() as i64, LIMIT + 1);
    // …and none holds the person off: hitting a cap is told when it resets.
    assert!(!over_limit(&mut conn, user, Utc::now()).await.unwrap());
    assert!(admit(&mut conn, user).await.unwrap().is_ok());
}

#[tokio::test]
async fn probes_of_shares_count_toward_the_limit() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let user = insert_test_user(&mut test_db());
    for _ in 0..=LIMIT {
        record(
            &mut conn,
            Some(user),
            Kind::LocalAi,
            "graphql.shareConnection",
        )
        .await
        .unwrap();
    }
    assert!(over_limit(&mut conn, user, Utc::now()).await.unwrap());
    let refused = admit(&mut conn, user).await.unwrap().unwrap_err();
    assert_eq!(refused.message, RATE_LIMITED_MESSAGE);
}
