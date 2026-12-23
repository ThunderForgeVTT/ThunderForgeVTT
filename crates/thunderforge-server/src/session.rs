//! Phase 4.9.B.2: Session Lifecycle Management
//!
//! What remains of the `players_online` bookkeeping:
//! 1. Touch last_seen on token mutations
//! 2. Clean up stale sessions (idle > 30 min)
//!
//! Rows were inserted only by the `/api/events/{world_id}` socket, which
//! nothing connected to and which was removed in spec 051 (research R7). Live
//! presence is held in memory (`AppState::presence`); nothing inserts into
//! this table now, so both functions below find nothing new to act on. They stay while
//! they have callers, and go with the table when it is dropped.

use chrono::{Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

const IDLE_THRESHOLD_SECS: i32 = 30 * 60; // 30 minutes

/// Touch last_seen for a player in a world
///
/// Called on every mutation to update activity timestamp.
/// Used by cleanup task to identify idle players.
pub async fn touch_last_seen(pool: PgPool, player_id: Uuid, world_id: Uuid) -> Result<(), String> {
    let mut conn = crate::db::acquire(&pool)
        .await
        .map_err(|e| format!("Pool error: {}", e))?;

    let now = Utc::now().naive_utc();

    sqlx::query!(
        "UPDATE players_online SET last_seen = $3, idle_duration_secs = 0, updated_at = $3
         WHERE player_id = $1 AND world_id = $2",
        player_id,
        world_id,
        now,
    )
    .execute(&mut *conn)
    .await
    .map_err(|e| format!("Failed to touch last_seen: {}", e))?;

    Ok(())
}

/// Spawn the session cleanup task
///
/// Runs periodically to:
/// 1. Calculate idle_duration_secs for all players
/// 2. Delete sessions idle for > 30 minutes
///
/// This prevents players_online from growing unbounded if clients crash
/// without sending disconnect messages.
pub fn spawn_session_cleanup_task(pool: PgPool) {
    crate::background::spawn_periodic(
        crate::resilience::supervisor::LoopName::SessionCleanup,
        std::time::Duration::from_secs(60),
        move || {
            let pool = pool.clone();
            async move {
                if let Err(e) = cleanup_idle_sessions(pool).await {
                    eprintln!("⚠️  Session cleanup error: {}", e);
                }
            }
        },
    );
}

/// Clean up idle sessions
async fn cleanup_idle_sessions(pool: PgPool) -> Result<(), String> {
    let mut conn = crate::db::acquire(&pool)
        .await
        .map_err(|e| format!("Pool error: {}", e))?;

    let now = Utc::now().naive_utc();
    let threshold = now - Duration::seconds(IDLE_THRESHOLD_SECS as i64);

    // Delete sessions idle for > threshold
    let deleted = sqlx::query!("DELETE FROM players_online WHERE last_seen < $1", threshold)
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("Failed to delete idle sessions: {}", e))?
        .rows_affected();

    if deleted > 0 {
        eprintln!("🧹 Cleaned up {} idle sessions", deleted);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_idle_threshold_constant() {
        // Verify idle threshold is 30 minutes
        assert_eq!(IDLE_THRESHOLD_SECS, 30 * 60);
        assert_eq!(IDLE_THRESHOLD_SECS, 1800);
    }

    #[test]
    fn test_idle_threshold_seconds() {
        let thirty_min_secs = IDLE_THRESHOLD_SECS as i64;
        let thirty_min_duration = Duration::seconds(thirty_min_secs);
        assert_eq!(thirty_min_duration.num_minutes(), 30);
    }
}
