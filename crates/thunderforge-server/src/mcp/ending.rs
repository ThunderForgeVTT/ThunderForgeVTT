//! Where connections end because something else ended (spec 107 FR-018,
//! FR-041): sessions, a password, an account's standing, a membership or a
//! claim. Each runs inside the caller's own transaction where it has one.

use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use crate::schema::{assistant_calls, assistant_connection_worlds, assistant_connections};

/// Ends every live connection of `user_id`, saying why. How many ended.
pub fn revoke_all(
    conn: &mut PgConnection,
    user_id: Uuid,
    reason: &str,
    now: DateTime<Utc>,
) -> QueryResult<usize> {
    diesel::update(
        assistant_connections::table
            .filter(assistant_connections::user_id.eq(user_id))
            .filter(assistant_connections::revoked_at.is_null()),
    )
    .set((
        assistant_connections::revoked_at.eq(now),
        assistant_connections::revoked_reason.eq(reason),
    ))
    .execute(conn)
}

fn connections_of(
    user_id: Uuid,
) -> assistant_connections::BoxedQuery<'static, diesel::pg::Pg, diesel::sql_types::Uuid> {
    assistant_connections::table
        .filter(assistant_connections::user_id.eq(user_id))
        .select(assistant_connections::id)
        .into_boxed()
}

/// `user_id` left `world_id`: their connections no longer reach it.
pub fn forget_world(conn: &mut PgConnection, user_id: Uuid, world_id: Uuid) -> QueryResult<usize> {
    diesel::delete(
        assistant_connection_worlds::table
            .filter(assistant_connection_worlds::world_id.eq(world_id))
            .filter(assistant_connection_worlds::connection_id.eq_any(connections_of(user_id))),
    )
    .execute(conn)
}

/// `user_id` no longer holds `actor_id`: connections as that character go.
pub fn forget_character(
    conn: &mut PgConnection,
    user_id: Uuid,
    actor_id: Uuid,
) -> QueryResult<usize> {
    diesel::delete(
        assistant_connection_worlds::table
            .filter(assistant_connection_worlds::actor_id.eq(actor_id))
            .filter(assistant_connection_worlds::connection_id.eq_any(connections_of(user_id))),
    )
    .execute(conn)
}

/// How long calls and idle connections are kept.
pub const KEEP_CALLS: chrono::Duration = chrono::Duration::days(90);

/// The daily sweep: connections idle past the limit are revoked as idle,
/// and calls older than [`KEEP_CALLS`] are pruned. `(revoked, pruned)`.
pub fn sweep(conn: &mut PgConnection, now: DateTime<Utc>) -> QueryResult<(usize, usize)> {
    let revoked = diesel::update(
        assistant_connections::table
            .filter(assistant_connections::revoked_at.is_null())
            .filter(assistant_connections::last_used_at.lt(now - crate::mcp::grant::IDLE_LIMIT)),
    )
    .set((
        assistant_connections::revoked_at.eq(now),
        assistant_connections::revoked_reason.eq("idle"),
    ))
    .execute(conn)?;
    let pruned =
        diesel::delete(assistant_calls::table.filter(assistant_calls::at.lt(now - KEEP_CALLS)))
            .execute(conn)?;
    Ok((revoked, pruned))
}

/// Spawns the daily sweep.
pub fn spawn_sweeper(pool: crate::state::DbPool) {
    crate::background::spawn_periodic(
        "assistant_sweep",
        std::time::Duration::from_secs(24 * 60 * 60),
        move || {
            let pool = pool.clone();
            async move {
                let Ok(mut conn) = pool.get() else { return };
                let result =
                    tokio::task::spawn_blocking(move || sweep(&mut conn, Utc::now())).await;
                if let Ok(Err(e)) = result {
                    eprintln!("⚠️  Assistant sweep error: {e}");
                }
            }
        },
    );
}

#[cfg(test)]
#[path = "connections_end_tests.rs"]
mod tests;
