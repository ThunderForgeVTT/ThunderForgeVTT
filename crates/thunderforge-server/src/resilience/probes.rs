//! Spec 127 US6 (contracts/probes.md): what `/api/healthz` and
//! `/api/readyz` answer.
//!
//! Liveness is the process: every supervised loop beating. It never touches
//! the database, so a database outage does not get the pod restarted (it
//! would come back to the same outage). Readiness is the database: a
//! `SELECT 1`, whatever the loops.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use super::supervisor::Supervisor;

/// `200` while every loop beats; `503 {"stalled":[...]}` otherwise.
pub fn liveness(supervisor: &Supervisor) -> Response {
    match supervisor.liveness() {
        Ok(()) => StatusCode::OK.into_response(),
        Err(stalled) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({
                "stalled": stalled.iter().map(|l| l.as_str()).collect::<Vec<_>>(),
            })),
        )
            .into_response(),
    }
}

/// `200` when the pool answers `SELECT 1`, `503` otherwise.
pub async fn readiness(pool: &sqlx::PgPool) -> Response {
    match sqlx::query("SELECT 1").execute(pool).await {
        Ok(_) => StatusCode::OK.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
