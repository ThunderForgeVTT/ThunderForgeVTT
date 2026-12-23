//! Where connections end because something else ended (spec 107 FR-018,
//! FR-041): sessions, a password, an account's standing, a membership or a
//! claim. Each runs inside the caller's own transaction where it has one.

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

/// Ends every live connection of `user_id`, saying why. How many ended.
pub async fn revoke_all(
    conn: &mut PgConnection,
    user_id: Uuid,
    reason: &str,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "UPDATE assistant_connections SET revoked_at = $2, revoked_reason = $3
         WHERE user_id = $1 AND revoked_at IS NULL",
        user_id,
        now,
        reason,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// `user_id` left `world_id`: their connections no longer reach it.
pub async fn forget_world(
    conn: &mut PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "DELETE FROM assistant_connection_worlds
         WHERE world_id = $1
           AND connection_id IN (SELECT id FROM assistant_connections WHERE user_id = $2)",
        world_id,
        user_id,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// `user_id` no longer holds `actor_id`: connections as that character go.
pub async fn forget_character(
    conn: &mut PgConnection,
    user_id: Uuid,
    actor_id: Uuid,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "DELETE FROM assistant_connection_worlds
         WHERE actor_id = $1
           AND connection_id IN (SELECT id FROM assistant_connections WHERE user_id = $2)",
        actor_id,
        user_id,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// How long calls and idle connections are kept.
pub const KEEP_CALLS: chrono::Duration = chrono::Duration::days(90);

/// The daily sweep: connections idle past the limit are revoked as idle,
/// and calls older than [`KEEP_CALLS`] are pruned. `(revoked, pruned)`.
pub async fn sweep(conn: &mut PgConnection, now: DateTime<Utc>) -> Result<(u64, u64), sqlx::Error> {
    let revoked = sqlx::query!(
        "UPDATE assistant_connections SET revoked_at = $1, revoked_reason = 'idle'
         WHERE revoked_at IS NULL AND last_used_at < $2",
        now,
        now - crate::mcp::grant::IDLE_LIMIT,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let pruned = sqlx::query!(
        "DELETE FROM assistant_calls WHERE at < $1",
        now - KEEP_CALLS,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok((revoked, pruned))
}

/// Spawns the daily sweep.
pub fn spawn_sweeper(pool: sqlx::PgPool) {
    crate::background::spawn_periodic(
        crate::resilience::supervisor::LoopName::McpEnding,
        std::time::Duration::from_secs(24 * 60 * 60),
        move || {
            let pool = pool.clone();
            async move {
                let Ok(mut conn) = crate::db::acquire(&pool).await else {
                    return;
                };
                if let Err(e) = sweep(&mut conn, Utc::now()).await {
                    eprintln!("⚠️  Assistant sweep error: {e}");
                }
                // Spec 124 (R5): refusals of someone else's connection are
                // kept as long as assistants' calls.
                if let Err(e) = crate::connection_refusals::prune(&mut conn, Utc::now()).await {
                    eprintln!("⚠️  Connection refusal sweep error: {e}");
                }
            }
        },
    );
}

#[cfg(test)]
#[path = "connections_end_tests.rs"]
mod tests;
