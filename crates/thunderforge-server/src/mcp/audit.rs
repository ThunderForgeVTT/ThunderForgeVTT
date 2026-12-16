//! Every assistant call leaves a row (spec 107, FR-031): which connection,
//! which tool, how it ended, how long it took and how much moved. The
//! arguments and results themselves are never stored.

use chrono::Utc;
use sqlx::PgConnection;
use uuid::Uuid;

/// How a call ended, as `assistant_calls.outcome` stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    /// Refused before it ran: scope, reach, a capability, or the switch.
    Refused,
    /// It ran, and the schema answered with errors.
    Error,
    RateLimited,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Refused => "refused",
            Outcome::Error => "error",
            Outcome::RateLimited => "rate_limited",
        }
    }
}

/// What one call measured.
#[derive(Debug, Clone)]
pub struct CallRecord<'a> {
    pub connection_id: Uuid,
    pub tool: &'a str,
    pub outcome: Outcome,
    pub duration_ms: u128,
    pub bytes_in: usize,
    pub bytes_out: usize,
}

fn clamp(value: impl TryInto<i32>) -> i32 {
    value.try_into().unwrap_or(i32::MAX)
}

pub async fn record_call(
    conn: &mut PgConnection,
    record: &CallRecord<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO assistant_calls
           (connection_id, tool, outcome, duration_ms, bytes_in, bytes_out)
         VALUES ($1, $2, $3, $4, $5, $6)",
        record.connection_id,
        record.tool,
        record.outcome.as_str(),
        clamp(record.duration_ms),
        clamp(record.bytes_in),
        clamp(record.bytes_out),
    )
    .execute(&mut *conn)
    .await?;
    touch_last_used(conn, record.connection_id).await
}

/// A call keeps its connection from the 90-day idle end (FR-024).
pub async fn touch_last_used(
    conn: &mut PgConnection,
    connection_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE assistant_connections SET last_used_at = $1 WHERE id = $2",
        Utc::now(),
        connection_id,
    )
    .execute(&mut *conn)
    .await
    .map(|_| ())
}
