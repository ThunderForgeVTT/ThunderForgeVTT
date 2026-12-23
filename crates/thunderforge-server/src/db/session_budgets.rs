//! Spec 127 US2 (research R9): budgets every request-pool session carries.
//!
//! A query that runs away, a transaction left open by a handler that went
//! wrong, or a wait on a lock somebody else holds each used to hold a
//! connection for as long as it liked; a pool of a few dozen goes quickly
//! that way. Each session of the request pool is opened with:
//!
//! - `statement_timeout` (30 s, `THUNDERFORGE_DB_STATEMENT_TIMEOUT_SECS`),
//! - `idle_in_transaction_session_timeout` (60 s,
//!   `THUNDERFORGE_DB_IDLE_TX_TIMEOUT_SECS`),
//! - `lock_timeout` (10 s, `THUNDERFORGE_DB_LOCK_TIMEOUT_SECS`),
//!
//! as startup parameters, so they hold from the first statement and cost no
//! round trip. The few jobs that are long on purpose (account and world
//! deletion, the export, the backfill) raise their own statement budget for
//! their transaction with [`long_job`]. Migrations run on their own
//! connection (`db::baseline::migrate_url`) and are not affected.

use std::time::Duration;

/// The three budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionBudgets {
    pub statement: Duration,
    pub idle_in_transaction: Duration,
    pub lock: Duration,
}

/// A long job's statement and idle budget.
pub const LONG_JOB: Duration = Duration::from_secs(300);

fn secs(lookup: &impl Fn(&str) -> Option<String>, name: &str, default: u64) -> Duration {
    Duration::from_secs(
        lookup(name)
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(default),
    )
}

impl SessionBudgets {
    /// From the process environment.
    pub fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// From `lookup`; a missing, unparsable or zero value keeps the default.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            statement: secs(&lookup, "THUNDERFORGE_DB_STATEMENT_TIMEOUT_SECS", 30),
            idle_in_transaction: secs(&lookup, "THUNDERFORGE_DB_IDLE_TX_TIMEOUT_SECS", 60),
            lock: secs(&lookup, "THUNDERFORGE_DB_LOCK_TIMEOUT_SECS", 10),
        }
    }
}

fn millis(d: Duration) -> String {
    format!("{}ms", d.as_millis())
}

/// Connect options for `url` whose sessions start with `budgets` set.
///
/// # Errors
///
/// The URL does not parse.
pub fn connect_options(
    url: &str,
    budgets: &SessionBudgets,
) -> Result<sqlx::postgres::PgConnectOptions, sqlx::Error> {
    let options: sqlx::postgres::PgConnectOptions = url.parse()?;
    Ok(options.options([
        ("statement_timeout", millis(budgets.statement)),
        (
            "idle_in_transaction_session_timeout",
            millis(budgets.idle_in_transaction),
        ),
        ("lock_timeout", millis(budgets.lock)),
    ]))
}

/// Raise this transaction's statement and idle budgets to [`LONG_JOB`]
/// (`SET LOCAL`: they end with the transaction).
///
/// # Errors
///
/// The `SET LOCAL` failed.
pub async fn long_job(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<(), sqlx::Error> {
    // Literal, to match `LONG_JOB`.
    sqlx::query("SET LOCAL statement_timeout = '300s'")
        .execute(&mut **tx)
        .await?;
    sqlx::query("SET LOCAL idle_in_transaction_session_timeout = '300s'")
        .execute(&mut **tx)
        .await?;
    Ok(())
}
