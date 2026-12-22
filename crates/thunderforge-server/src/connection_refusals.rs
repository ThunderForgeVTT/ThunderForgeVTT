//! Spec 124 (research R5): refusals of someone else's connection.
//!
//! Every owner check on a connection path that turns a caller away calls
//! [`record`]: one row (who asked, which kind and path, when; never the id
//! they asked for, so the record cannot map who has what connected) and one
//! count in telemetry by kind and path only (Constitution VII). A person past
//! [`LIMIT`] refusals within [`WINDOW`] gets the rate-limit answer on
//! connection paths until the window passes ([`over_limit`]).

use async_graphql::ErrorExtensions as _;
use chrono::{DateTime, Utc};
use opentelemetry::KeyValue;
use sqlx::PgConnection;
use uuid::Uuid;

/// Refusals one person may collect within [`WINDOW`] before connection
/// paths answer them with the rate limit.
pub const LIMIT: i64 = 30;

/// The rate limit's window.
pub const WINDOW: chrono::Duration = chrono::Duration::minutes(10);

/// How long a refusal is kept.
pub const KEEP: chrono::Duration = chrono::Duration::days(90);

/// The code a rate-limited connection request is answered with.
pub const RATE_LIMITED: &str = "RATE_LIMITED";

/// What the rate-limited answer says.
pub const RATE_LIMITED_MESSAGE: &str =
    "Too many requests for things that are not yours. Try again in a few minutes.";

/// Which kind of connection was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Assistant,
    LocalAi,
    DndBeyond,
    Discord,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Assistant => "assistant",
            Kind::LocalAi => "local_ai",
            Kind::DndBeyond => "dndbeyond",
            Kind::Discord => "discord",
        }
    }
}

/// Records one refusal and counts it. `path` is a fixed name from code.
pub async fn record(
    conn: &mut PgConnection,
    user_id: Option<Uuid>,
    kind: Kind,
    path: &'static str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO connection_refusals (id, user_id, kind, path) VALUES ($1, $2, $3, $4)",
        Uuid::now_v7(),
        user_id,
        kind.as_str(),
        path,
    )
    .execute(&mut *conn)
    .await?;
    count(kind, path);
    Ok(())
}

/// The telemetry count: kind and path, nothing else.
pub fn count(kind: Kind, path: &'static str) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.connection_refusals.add(
            1,
            &[
                KeyValue::new("kind", kind.as_str()),
                KeyValue::new("path", path),
            ],
        );
    }
}

/// Whether `user_id` is past [`LIMIT`] refusals within [`WINDOW`] of `now`.
/// Spec 125 (D12): a share's own rules refusing (`share.*` paths: its cap,
/// a pause, a target it does not cover) are on the record but are not
/// probes, so they do not count.
pub async fn over_limit(
    conn: &mut PgConnection,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM connection_refusals
           WHERE user_id = $1 AND at > $2 AND path NOT LIKE 'share.%'"#,
        user_id,
        now - WINDOW,
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(n >= LIMIT)
}

/// The GraphQL answer for a rate-limited connection request.
pub fn rate_limited() -> async_graphql::Error {
    async_graphql::Error::new(RATE_LIMITED_MESSAGE)
        .extend_with(|_, ext| ext.set("code", RATE_LIMITED))
}

/// For an owner check on a GraphQL path: `Err(rate_limited)` when the
/// person is past the limit. Run before the lookup, so the owner's own
/// requests wait out the window too.
pub async fn admit(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Result<(), async_graphql::Error>, sqlx::Error> {
    Ok(if over_limit(conn, user_id, Utc::now()).await? {
        Err(rate_limited())
    } else {
        Ok(())
    })
}

/// Refusals older than [`KEEP`] go. How many went.
pub async fn prune(conn: &mut PgConnection, now: DateTime<Utc>) -> Result<u64, sqlx::Error> {
    Ok(
        sqlx::query!("DELETE FROM connection_refusals WHERE at < $1", now - KEEP)
            .execute(&mut *conn)
            .await?
            .rows_affected(),
    )
}

/// Administrators: refusals by kind, path and day, newest day first. Never
/// who asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusalCount {
    pub kind: String,
    pub path: String,
    pub day: chrono::NaiveDate,
    pub count: i64,
}

pub async fn counts(
    conn: &mut PgConnection,
    since: DateTime<Utc>,
) -> Result<Vec<RefusalCount>, sqlx::Error> {
    Ok(sqlx::query!(
        r#"SELECT kind, path, (at AT TIME ZONE 'UTC')::date AS "day!", count(*) AS "count!"
           FROM connection_refusals WHERE at >= $1
           GROUP BY 1, 2, 3 ORDER BY 3 DESC, 1, 2"#,
        since,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|r| RefusalCount {
        kind: r.kind,
        path: r.path,
        day: r.day,
        count: r.count,
    })
    .collect())
}

#[cfg(test)]
#[path = "connection_refusals_tests.rs"]
mod tests;

/// A request for someone else's assistant connection, recorded and counted.
/// A failure to record never changes the answer.
pub async fn refused_assistant(conn: &mut PgConnection, user_id: Uuid, path: &'static str) {
    let _ = record(conn, Some(user_id), Kind::Assistant, path).await;
}
