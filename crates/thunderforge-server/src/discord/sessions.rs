//! A world's play sessions (spec 123 T044, research D7, owner 2026-12-21).
//!
//! A session starts when the Game Master presses Start session and ends when
//! they press End session; each press is a world event
//! (`SESSION_STARTED`, `SESSION_ENDED`), and nothing else starts or ends one.
//! Whether a session is under way is read from the latest of the two. A
//! world whose channel hears sessions is told of each (`post_sources`).
//!
//! Neither is gated by a pause: ending a session is often what a pause is
//! for, and starting one says nothing about play.

use async_graphql::{Context, Error, Object, Result as GraphQLResult, SimpleObject};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::state::AppState;
use crate::world_events::{
    EVENT_CODE_SESSION_ENDED, EVENT_CODE_SESSION_STARTED, record_world_event_pg,
};

/// Whether a session is under way, and since when.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
#[graphql(name = "WorldSession")]
pub struct WorldSession {
    pub world_id: Uuid,
    pub in_progress: bool,
    /// RFC 3339; when the session under way started, or the last one ended.
    pub since: Option<String>,
}

pub const ONLY_THE_GM: &str = "Only the world's Game Master starts and ends its sessions.";
pub const ALREADY_STARTED: &str = "A session is already under way.";
pub const NOT_STARTED: &str = "No session is under way.";

/// The session state of `world_id`, from its latest start or end.
pub async fn world_session_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> Result<WorldSession, sqlx::Error> {
    // The codes are written out, not bound, so the planner can use the
    // partial index that holds only them (migration
    // `world_session_events`): 48 is SESSION_STARTED, 49 SESSION_ENDED.
    const _: () = assert!(EVENT_CODE_SESSION_STARTED == 48 && EVENT_CODE_SESSION_ENDED == 49);
    let latest = sqlx::query!(
        "SELECT event_code, created_at FROM world_events
         WHERE world_id = $1 AND event_code IN (48, 49)
         ORDER BY id DESC LIMIT 1",
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(WorldSession {
        world_id,
        in_progress: latest
            .as_ref()
            .is_some_and(|row| row.event_code == EVENT_CODE_SESSION_STARTED),
        since: latest.map(|row| row.created_at.and_utc().to_rfc3339()),
    })
}

/// Start (`started`) or end a session of `world_id`, as `user_id`: the
/// world's Game Master. Records the event, tells the channel when the world
/// posts sessions, and answers the new state.
pub async fn change_session_pg(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    started: bool,
) -> GraphQLResult<WorldSession> {
    if !crate::auth::world_membership::is_dm_of_world_on(conn, user_id, is_admin, world_id).await {
        return Err(Error::new(ONLY_THE_GM));
    }
    let event_id = {
        use sqlx::Connection as _;
        let mut tx = conn.begin().await?;
        // One start or end at a time per world: the second waits, then sees
        // the first's event.
        sqlx::query!("SELECT id FROM worlds WHERE id = $1 FOR UPDATE", world_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| Error::new("World not found"))?;
        let now = world_session_pg(&mut tx, world_id).await?;
        match (now.in_progress, started) {
            (true, true) => return Err(Error::new(ALREADY_STARTED)),
            (false, false) => return Err(Error::new(NOT_STARTED)),
            _ => {}
        }
        let code = if started {
            EVENT_CODE_SESSION_STARTED
        } else {
            EVENT_CODE_SESSION_ENDED
        };
        let event_id = record_world_event_pg(
            &mut tx,
            world_id,
            code,
            Some(serde_json::json!({ "byUserId": user_id })),
            user_id,
        )
        .await?;
        tx.commit().await?;
        event_id
    };
    if let Err(e) =
        crate::discord::post_sources::session_changed(conn, state, world_id, event_id, started)
            .await
    {
        tracing::warn!(error = %e, "could not queue a Discord post for a session");
    }
    Ok(world_session_pg(conn, world_id).await?)
}

async fn change(ctx: &Context<'_>, world_id: Uuid, started: bool) -> GraphQLResult<WorldSession> {
    let state = app_state(ctx)?;
    let user = authenticated_user(ctx)?;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    change_session_pg(
        &mut conn,
        state,
        user.user_id,
        user.is_admin,
        world_id,
        started,
    )
    .await
}

#[derive(Default)]
pub struct WorldSessionQuery;

#[Object]
impl WorldSessionQuery {
    /// Spec 123: whether a session of this world is under way. Members.
    async fn world_session(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<WorldSession> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        crate::graphql::require_visible_world(state, user.user_id, user.is_admin, world_id).await?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        Ok(world_session_pg(&mut conn, world_id).await?)
    }
}

#[derive(Default)]
pub struct WorldSessionMutation;

#[Object]
impl WorldSessionMutation {
    /// Start a session of this world (Game Master only). Recorded as a world
    /// event; a world whose Discord channel hears sessions is told. Refused
    /// while one is under way.
    #[graphql(directive = mcp::apply(crate::mcp::scopes::CONNECTIONS_WRITE.to_owned(), None))]
    async fn start_world_session(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<WorldSession> {
        change(ctx, world_id, true).await
    }

    /// End the session under way (Game Master only). Recorded as a world
    /// event; a world whose Discord channel hears sessions is told.
    #[graphql(directive = mcp::apply(crate::mcp::scopes::CONNECTIONS_WRITE.to_owned(), None))]
    async fn end_world_session(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<WorldSession> {
        change(ctx, world_id, false).await
    }
}
