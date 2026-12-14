//! Every assistant call leaves a row (spec 107, FR-031): which connection,
//! which tool, how it ended, how long it took and how much moved. The
//! arguments and results themselves are never stored.

use chrono::Utc;
use diesel::prelude::*;
use uuid::Uuid;

use super::models::NewAssistantCall;
use crate::schema::{assistant_calls, assistant_connections};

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

pub fn record_call(conn: &mut PgConnection, record: &CallRecord<'_>) -> QueryResult<()> {
    diesel::insert_into(assistant_calls::table)
        .values(NewAssistantCall {
            connection_id: record.connection_id,
            tool: record.tool,
            outcome: record.outcome.as_str(),
            duration_ms: clamp(record.duration_ms),
            bytes_in: clamp(record.bytes_in),
            bytes_out: clamp(record.bytes_out),
        })
        .execute(conn)?;
    touch_last_used(conn, record.connection_id)
}

/// A call keeps its connection from the 90-day idle end (FR-024).
pub fn touch_last_used(conn: &mut PgConnection, connection_id: Uuid) -> QueryResult<()> {
    diesel::update(assistant_connections::table.find(connection_id))
        .set(assistant_connections::last_used_at.eq(Utc::now()))
        .execute(conn)
        .map(|_| ())
}
