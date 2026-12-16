//! Small DB helpers, and the authorization checks every mutation here
//! starts with.

use super::*;

/// A pooled connection, refused in the words every resolver here has always
/// used.
pub(crate) async fn acquire(
    state: &AppState,
) -> GraphQLResult<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))
}

// ============================================================================
// Small DB helpers (mirroring world_events.rs::world_id_for_scene's pattern
// for other FK lookups)
// ============================================================================

pub(crate) async fn load_session_row(
    conn: &mut PgConnection,
    session_id: Uuid,
) -> Result<GenieSession, String> {
    sqlx::query_as!(
        GenieSession,
        "SELECT id, world_id, wishes_remaining, doom_clock_current, doom_clock_max, status,
                created_by, created_at, updated_at
         FROM world_genie_sessions WHERE id = $1 LIMIT 1",
        session_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| "Genie session not found".to_string())
}

pub(crate) async fn load_puzzle_clock_row(
    conn: &mut PgConnection,
    clock_id: Uuid,
) -> Result<GeniePuzzleClock, String> {
    sqlx::query_as!(
        GeniePuzzleClock,
        "SELECT id, session_id, label, segments_current, segments_max, resolved_at,
                created_at, updated_at
         FROM world_genie_puzzle_clocks WHERE id = $1 LIMIT 1",
        clock_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| "Puzzle Clock not found".to_string())
}

/// Every Puzzle Clock of a session, oldest first.
pub(crate) async fn puzzle_clocks_of_session(
    conn: &mut PgConnection,
    session_id: Uuid,
) -> Result<Vec<GeniePuzzleClock>, sqlx::Error> {
    sqlx::query_as!(
        GeniePuzzleClock,
        "SELECT id, session_id, label, segments_current, segments_max, resolved_at,
                created_at, updated_at
         FROM world_genie_puzzle_clocks WHERE session_id = $1
         ORDER BY created_at ASC",
        session_id
    )
    .fetch_all(&mut *conn)
    .await
}

pub(crate) async fn load_puzzle_clocks_for_session(
    conn: &mut PgConnection,
    session_id: Uuid,
) -> Result<Vec<GeniePuzzleClock>, String> {
    puzzle_clocks_of_session(conn, session_id)
        .await
        .map_err(|e| format!("Failed to load puzzle clocks: {e}"))
}

/// FR-016: the session's win condition — every Puzzle Clock row for the
/// session has a non-null `resolved_at`. A session with zero Puzzle
/// Clocks never "wins" by this check (vacuous truth is deliberately
/// excluded — `!clocks.is_empty()`).
pub(crate) fn all_puzzle_clocks_resolved(clocks: &[GeniePuzzleClock]) -> bool {
    !clocks.is_empty() && clocks.iter().all(|c| c.resolved_at.is_some())
}

pub(crate) async fn load_holding_quantity(
    conn: &mut PgConnection,
    session_id: Uuid,
    actor_id: Uuid,
    resource_type: &str,
) -> Result<i32, String> {
    sqlx::query_scalar!(
        "SELECT quantity FROM world_genie_resource_holdings
         WHERE session_id = $1 AND actor_id = $2 AND resource_type = $3 LIMIT 1",
        session_id,
        actor_id,
        resource_type
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| format!("Failed to load holding: {e}"))
    .map(|v| v.unwrap_or(0))
}

/// Sets a holding row to an absolute `new_quantity` (upsert on the
/// `(session_id, actor_id, resource_type)` unique constraint,
/// data-model.md's validation rule that holdings are incremented/
/// decremented in place rather than appended as new rows). Caller is
/// responsible for having already validated `new_quantity >= 0`.
pub(crate) async fn set_holding_quantity(
    conn: &mut PgConnection,
    session_id: Uuid,
    actor_id: Uuid,
    resource_type: &str,
    new_quantity: i32,
) -> Result<GenieResourceHolding, String> {
    let now = Utc::now().naive_utc();
    sqlx::query_as!(
        GenieResourceHolding,
        "INSERT INTO world_genie_resource_holdings
             (session_id, actor_id, resource_type, quantity, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (session_id, actor_id, resource_type)
         DO UPDATE SET quantity = EXCLUDED.quantity, updated_at = EXCLUDED.updated_at
         RETURNING id, session_id, actor_id, resource_type, quantity, created_at, updated_at",
        session_id,
        actor_id,
        resource_type,
        new_quantity,
        now
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| format!("Failed to update holding: {e}"))
}

/// The world an actor belongs to.
pub(crate) async fn world_of_actor(conn: &mut PgConnection, actor_id: Uuid) -> GraphQLResult<Uuid> {
    sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Actor not found"))
}

pub(crate) async fn require_member_of_session_world(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
) -> GraphQLResult<Uuid> {
    let mut conn = acquire(state).await?;
    let session = load_session_row(&mut conn, session_id)
        .await
        .map_err(Error::new)?;
    require_world_member_pg(&mut conn, user_id, session.world_id)
        .await
        .map_err(|_| Error::new("You must be a member of this world"))?;
    Ok(session.world_id)
}

/// Error type for transactions that need to reject with a specific
/// human-readable message (e.g. "insufficient holding") as well as
/// propagate ordinary database errors via `?`. Returning it drops the
/// transaction uncommitted, which rolls it back.
pub(crate) enum TxError {
    Db(sqlx::Error),
    Msg(String),
}

impl From<sqlx::Error> for TxError {
    fn from(e: sqlx::Error) -> Self {
        TxError::Db(e)
    }
}

impl From<TxError> for String {
    fn from(e: TxError) -> Self {
        match e {
            TxError::Db(inner) => format!("Database error: {inner}"),
            TxError::Msg(msg) => msg,
        }
    }
}

/// "Do I control this actor" for Session Resource purposes: the world's
/// GM always controls every actor (mirrors `is_dm_of_world`'s role
/// everywhere else in this file), or the actor's `world_actors.owned_by`
/// column names this caller directly — the same column the live-play
/// token-ownership check already keys off of (`owner_user_id` on the
/// `tokens` table, `apps/web/src/engine/world/sync/tokens.ts`'s
/// `moveOwnToken` path), rather than the separate, more granular
/// `world_actor_permissions` "ownership block" (spec 010) that specs
/// 011/013's DM-only *content* mutations use — that block defaults every
/// non-DM member to `Viewer` with no automatic `Owner` grant for a
/// claimed/created player character, which would make a player unable
/// to trade or spend their own Session Resources without an explicit
/// GM-granted permission row.
///
/// Spec 019 fix: `owned_by` alone isn't the whole story — a real player's
/// character, per spec 017's onboarding flow, is one the *GM* created and
/// the *player* then claimed via `world_actor_claims` (join
/// `world_members`); `owned_by` stays the GM/creator forever, it never
/// transfers on claim. Without also checking the claim, any player who
/// joined the normal way (not one who created their own actor) got
/// "You do not control this actor" for every Session Resource action
/// tied to their own character — found live while wiring
/// `genieTradeProposals` and confirmed via a real two-account e2e run
/// (`genie-resource-trade.spec.ts`).
pub(crate) async fn caller_controls_actor(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<bool> {
    let mut conn = acquire(state).await?;
    caller_controls_actor_on(&mut conn, user_id, is_admin, actor_id).await
}

/// [`caller_controls_actor`] on a connection the caller already holds. A
/// mutation that still holds its connection must use this: asking the pool
/// for a second one meanwhile waits on itself under load (spec 109 T043).
pub(crate) async fn caller_controls_actor_on(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<bool> {
    let actor = sqlx::query!(
        "SELECT world_id, owned_by FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Actor not found"))?;
    let (world_id, owned_by) = (actor.world_id, actor.owned_by);

    let claimed_by_user_id = sqlx::query_scalar!(
        "SELECT wm.user_id FROM world_actor_claims c
         JOIN world_members wm ON wm.id = c.world_member_id
         WHERE c.actor_id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to load actor claim: {e}")))?;

    if owned_by == user_id || claimed_by_user_id == Some(user_id) {
        return Ok(true);
    }
    Ok(is_dm_of_world_on(conn, user_id, is_admin, world_id).await)
}

pub(crate) async fn require_caller_controls_actor(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<()> {
    if !caller_controls_actor(state, user_id, is_admin, actor_id).await? {
        return Err(Error::new("You do not control this actor"));
    }
    Ok(())
}
