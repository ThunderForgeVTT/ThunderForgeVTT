//! Spec 107 T083 (SC-010): the operator's report of what assistants wrote,
//! per account and month: content writes and their bytes, and books brought
//! in through import links. It is what the operator watches for storage,
//! ahead of a supporter tier; nobody but an administrator reads it, and no
//! assistant can (it is not on the MCP surface).
//!
//! It counts by the person the writing was for, from the write records
//! themselves, so a connection that has since been revoked still counts.

use async_graphql::{Context, Object, Result, SimpleObject};
use chrono::{DateTime, Months, Utc};
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Text, Timestamptz, Uuid as SqlUuid};

use super::assistants::{blocking, month_start};
use super::helpers::{admin_user, app_state};
use super::mutations_sheet_import::GraphQLUserSummary;
use crate::sheet_import::records::person;

/// One account's assistant writing in one month.
#[derive(SimpleObject, Debug, Clone)]
pub struct AssistantAccountUsage {
    pub user: GraphQLUserSummary,
    /// `YYYY-MM`, in UTC.
    pub month: String,
    /// Content written through assistants (lore, characters, items, ...).
    pub content_writes: i32,
    /// Bytes of that content plus books imported through assistant links.
    pub bytes_written: i32,
}

#[derive(QueryableByName)]
struct Row {
    #[diesel(sql_type = SqlUuid)]
    user_id: uuid::Uuid,
    #[diesel(sql_type = Text)]
    month: String,
    #[diesel(sql_type = BigInt)]
    writes: i64,
    #[diesel(sql_type = BigInt)]
    bytes: i64,
}

/// The `months` most recent months (this one included), busiest first
/// within each month.
pub fn usage_by_account(
    conn: &mut PgConnection,
    months: u32,
    now: DateTime<Utc>,
) -> QueryResult<Vec<AssistantAccountUsage>> {
    let since = month_start(now)
        .checked_sub_months(Months::new(months.saturating_sub(1)))
        .unwrap_or(DateTime::<Utc>::MIN_UTC);
    let rows: Vec<Row> = diesel::sql_query(
        "SELECT user_id, month, sum(writes)::bigint AS writes, sum(bytes)::bigint AS bytes
         FROM (
           SELECT user_id, to_char(at AT TIME ZONE 'UTC', 'YYYY-MM') AS month,
                  count(*) AS writes, coalesce(sum(bytes), 0)::bigint AS bytes
           FROM content_ai_writes WHERE at >= $1 GROUP BY 1, 2
           UNION ALL
           SELECT user_id, to_char(used_at AT TIME ZONE 'UTC', 'YYYY-MM'),
                  0, coalesce(sum(bytes), 0)::bigint
           FROM assistant_import_links
           WHERE bytes IS NOT NULL AND used_at >= $1 GROUP BY 1, 2
         ) per_source
         GROUP BY user_id, month
         ORDER BY month DESC, bytes DESC, user_id",
    )
    .bind::<Timestamptz, _>(since)
    .load(conn)?;
    let clamp = |n: i64| n.min(i32::MAX as i64) as i32;
    rows.into_iter()
        .map(|row| {
            Ok(AssistantAccountUsage {
                user: person(conn, row.user_id)?.into(),
                month: row.month,
                content_writes: clamp(row.writes),
                bytes_written: clamp(row.bytes),
            })
        })
        .collect()
}

#[derive(Default)]
pub struct AssistantReportQuery;

#[Object]
impl AssistantReportQuery {
    /// What assistants wrote, per account and month, for the operator.
    /// Administrators only. `months` counts back from this one (1 to 24,
    /// default 3).
    async fn assistant_usage_by_account(
        &self,
        ctx: &Context<'_>,
        #[graphql(default = 3)] months: i32,
    ) -> Result<Vec<AssistantAccountUsage>> {
        let _ = admin_user(ctx)?;
        let months = months.clamp(1, 24) as u32;
        blocking(app_state(ctx)?, move |conn| {
            usage_by_account(conn, months, Utc::now())
        })
        .await
    }
}

#[cfg(test)]
#[path = "assistants_report_tests.rs"]
mod tests;
