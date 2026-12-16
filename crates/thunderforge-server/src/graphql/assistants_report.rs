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

use super::assistants::month_start;
use super::helpers::{admin_user, app_state};
use super::mutations_sheet_import::GraphQLUserSummary;
use crate::db;
use crate::sheet_import::records::person_pg;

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

/// The `months` most recent months (this one included), busiest first
/// within each month.
pub async fn usage_by_account(
    conn: &mut sqlx::PgConnection,
    months: u32,
    now: DateTime<Utc>,
) -> Result<Vec<AssistantAccountUsage>, sqlx::Error> {
    let since = month_start(now)
        .checked_sub_months(Months::new(months.saturating_sub(1)))
        .unwrap_or(DateTime::<Utc>::MIN_UTC);
    let rows = sqlx::query!(
        r#"SELECT user_id AS "user_id!", month AS "month!",
                  sum(writes)::bigint AS "writes!", sum(bytes)::bigint AS "bytes!"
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
         ORDER BY month DESC, sum(bytes) DESC, user_id"#,
        since,
    )
    .fetch_all(&mut *conn)
    .await?;
    let clamp = |n: i64| n.min(i32::MAX as i64) as i32;
    let mut usage = Vec::with_capacity(rows.len());
    for row in rows {
        usage.push(AssistantAccountUsage {
            user: person_pg(conn, row.user_id).await?.into(),
            month: row.month,
            content_writes: clamp(row.writes),
            bytes_written: clamp(row.bytes),
        });
    }
    Ok(usage)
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
        let mut conn = db::acquire(&app_state(ctx)?.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;
        usage_by_account(&mut conn, months, Utc::now())
            .await
            .map_err(|e| async_graphql::Error::new(e.to_string()))
    }
}

#[cfg(test)]
#[path = "assistants_report_tests.rs"]
mod tests;
