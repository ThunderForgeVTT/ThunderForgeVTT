//! Spec 127 T055: liveness follows the supervised loops and never the
//! database; readiness follows the database and never the loops.

use std::time::Duration;

use axum::body::to_bytes;
use axum::http::StatusCode;

use super::probes::{liveness, readiness};
use super::supervisor::{LoopName, Supervisor};

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

fn closed_pool() -> sqlx::PgPool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy(&crate::test_support::test_database_url())
        .expect("lazy")
}

#[tokio::test(start_paused = true)]
async fn liveness_names_a_stalled_loop_and_ignores_the_database() {
    let supervisor = Supervisor::new();
    supervisor.spawn_loop(LoopName::MailSchedule, Duration::from_secs(1), |_| {
        std::future::pending::<()>()
    });
    assert_eq!(liveness(&supervisor).status(), StatusCode::OK);

    tokio::time::advance(Duration::from_secs(121)).await;
    let stalled = liveness(&supervisor);
    assert_eq!(stalled.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        json(stalled).await,
        serde_json::json!({ "stalled": ["mail_schedule"] })
    );
    supervisor.stop_all();
}

#[tokio::test]
async fn liveness_is_fine_with_the_pool_closed_and_readiness_is_not() {
    let supervisor = Supervisor::new();
    let pool = closed_pool();
    pool.close().await;
    assert_eq!(liveness(&supervisor).status(), StatusCode::OK);
    assert_eq!(
        readiness(&pool).await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

/// Readiness reads the pool only: an open one answers 200 even while the
/// loops are failing (here, one that ends at once and is restarting).
#[tokio::test]
async fn readiness_answers_from_the_database_whatever_the_loops() {
    let supervisor = Supervisor::new();
    supervisor.spawn_loop(LoopName::MailSchedule, Duration::from_secs(1), |_| async {});
    let state = crate::test_support::test_app_state();
    assert_eq!(readiness(&state.pg).await.status(), StatusCode::OK);
    supervisor.stop_all();
}
