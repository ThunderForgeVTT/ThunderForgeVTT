//! Spec 109: database access through sqlx.
//!
//! - `MIGRATOR` and `baseline`: the schema, brought up to date at start.
//! - `pool_options`: the pool, sized by the same rules as the r2d2 pool it
//!   replaces (`thunderforge_pg::pool`).
//! - `acquire`: a connection, with the wait recorded for telemetry.
//! - `errors`: a failed query, classified the way call sites branch on it.

pub mod baseline;
pub mod errors;

pub use errors::Failure;

use std::time::{Duration, Instant};

/// Every migration, embedded at build time: what the server runs at start
/// and `thunderforge migrate` runs on its own. Tests build theirs from the
/// directory at run time instead (`test_support`), so a new migration needs
/// no rebuild of the test binaries.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Pool options with the numbers the r2d2 pool used (R5): the same maximum,
/// minimum idle and checkout timeout, from the same environment variable.
pub fn pool_options(sizing: &thunderforge_pg::PoolSizing) -> sqlx::postgres::PgPoolOptions {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(sizing.max_size)
        .min_connections(sizing.min_idle)
        .acquire_timeout(Duration::from_secs(sizing.connection_timeout_secs))
}

/// A pooled connection, with how long the checkout waited reported to the
/// pool telemetry (`telemetry::pool_events::record_acquire`).
pub async fn acquire(
    pool: &sqlx::PgPool,
) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, sqlx::Error> {
    let started = Instant::now();
    let conn = pool.acquire().await;
    crate::telemetry::pool_events::record_acquire(started.elapsed(), conn.as_ref().map(|_| ()));
    conn
}

#[cfg(test)]
mod baseline_tests;
