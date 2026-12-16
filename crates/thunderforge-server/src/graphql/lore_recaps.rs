//! Spec 108 US5 (FR-033): session recaps. The Game Master's account of each
//! session, numbered in order and read by every member, its `[[links]]`
//! stored like lore's so an entry can say the last session it came up in.
//! A reader sees a link only where they may see its target.

use async_graphql::{
    ComplexObject, Context, Error, ErrorExtensions, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::{NaiveDate, Utc};
use sqlx::pool::PoolConnection;
use sqlx::{Connection as _, PgConnection, Postgres};
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::blocks::{Segment, segments};
use crate::markdown::links::{LinkReader, LinkSource, extract_and_resolve_pg, replace_links_pg};
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

const MAX_TITLE_CHARS: usize = 200;
const MAX_BODY_CHARS: usize = 100_000;

/// One session's recap.
#[derive(SimpleObject, Debug, Clone, PartialEq)]
#[graphql(complex)]
pub struct SessionRecap {
    pub id: Uuid,
    #[graphql(skip)]
    pub world_id: Uuid,
    /// The session's place in order, from 1.
    pub number: i32,
    pub title: String,
    /// The day the session was played, in our world.
    pub played_on: Option<NaiveDate>,
    /// The Markdown as written.
    pub body: String,
}

#[ComplexObject]
impl SessionRecap {
    /// The recap as HTML, each link shown only where the reader may see
    /// its target.
    async fn body_html(&self, ctx: &Context<'_>) -> GraphQLResult<String> {
        crate::graphql::queries::lore::render_lore_content(
            ctx,
            self.world_id,
            &self.body,
            crate::graphql::queries::lore::LinksFrom::Stored(LinkSource::SessionRecap(self.id)),
            false,
        )
        .await
    }
}

/// The recap an entry last came up in.
#[derive(SimpleObject, Debug, Clone, PartialEq)]
pub struct SessionRecapRef {
    pub id: Uuid,
    pub number: i32,
    pub title: String,
}

fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

async fn connection(state: &AppState) -> GraphQLResult<PoolConnection<Postgres>> {
    crate::db::acquire(&state.pg).await.map_err(database)
}

fn only_the_gm() -> Error {
    Error::new("Only whoever runs the world writes its session recaps")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

/// The recap's title and body as they will be kept, or why not.
fn tidy(title: &str, body: &str) -> GraphQLResult<(String, String)> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(Error::new(format!(
            "A recap needs a title of 1 to {MAX_TITLE_CHARS} characters"
        )));
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(Error::new(format!(
            "A recap holds at most {MAX_BODY_CHARS} characters"
        )));
    }
    // Every member reads a recap: a secret has no place in one.
    if segments(body)
        .into_iter()
        .any(|s| matches!(s, Segment::Secret { .. }))
    {
        return Err(Error::new(
            "Every player reads a recap: keep secrets in lore entries",
        ));
    }
    Ok((title.to_owned(), body.to_owned()))
}

/// Stores the recap's links as the Game Master resolves them: recaps are
/// the Game Master's, and a reader sees a link only to what they may.
async fn store_links(
    conn: &mut PgConnection,
    world_id: Uuid,
    id: Uuid,
    body: &str,
) -> Result<(), sqlx::Error> {
    let (_, links) =
        extract_and_resolve_pg(conn, world_id, body, &LinkReader::game_master()).await?;
    replace_links_pg(conn, LinkSource::SessionRecap(id), &links).await
}

async fn load(conn: &mut PgConnection, id: Uuid) -> GraphQLResult<SessionRecap> {
    sqlx::query_as!(
        SessionRecap,
        "SELECT id, world_id, number, title, played_on, body
         FROM world_session_recaps WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?
    .ok_or_else(|| Error::new("No such recap"))
}

/// Testable core of `worldSessionRecaps`: the latest session first.
pub async fn world_session_recaps_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> GraphQLResult<Vec<SessionRecap>> {
    sqlx::query_as!(
        SessionRecap,
        "SELECT id, world_id, number, title, played_on, body
         FROM world_session_recaps WHERE world_id = $1
         ORDER BY number DESC",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)
}

/// Testable core of `createSessionRecap`: numbered after the last.
pub async fn create_session_recap_pg(
    conn: &mut PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
    title: &str,
    body: &str,
    played_on: Option<NaiveDate>,
) -> GraphQLResult<SessionRecap> {
    if !viewer.runs_world_pg(conn, world_id).await {
        return Err(only_the_gm());
    }
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(Error::from)?;
    let (title, body) = tidy(title, body)?;
    let id = async {
        let mut tx = conn.begin().await?;
        let last: Option<i32> = sqlx::query_scalar!(
            "SELECT MAX(number) FROM world_session_recaps WHERE world_id = $1",
            world_id
        )
        .fetch_one(&mut *tx)
        .await?;
        let id = Uuid::now_v7();
        let now = Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_session_recaps
                 (id, world_id, number, title, played_on, body, created_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            id,
            world_id,
            last.unwrap_or(0) + 1,
            title,
            played_on,
            body,
            viewer.user_id,
            now,
            now,
        )
        .execute(&mut *tx)
        .await?;
        store_links(&mut tx, world_id, id, &body).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(id)
    }
    .await
    .map_err(database)?;
    load(conn, id).await
}

/// Testable core of `updateSessionRecap`.
pub async fn update_session_recap_pg(
    conn: &mut PgConnection,
    viewer: &Viewer,
    id: Uuid,
    title: &str,
    body: &str,
    played_on: Option<NaiveDate>,
) -> GraphQLResult<SessionRecap> {
    let recap = load(conn, id).await?;
    if !viewer.runs_world_pg(conn, recap.world_id).await {
        return Err(only_the_gm());
    }
    refuse_if_paused_pg(conn, recap.world_id)
        .await
        .map_err(Error::from)?;
    let (title, body) = tidy(title, body)?;
    async {
        let mut tx = conn.begin().await?;
        sqlx::query!(
            "UPDATE world_session_recaps
             SET title = $2, played_on = $3, body = $4, updated_at = $5
             WHERE id = $1",
            id,
            title,
            played_on,
            body,
            Utc::now().naive_utc(),
        )
        .execute(&mut *tx)
        .await?;
        store_links(&mut tx, recap.world_id, id, &body).await?;
        tx.commit().await
    }
    .await
    .map_err(database)?;
    load(conn, id).await
}

/// Testable core of `deleteSessionRecap`. The sessions after it keep
/// their numbers: a number is the session's, not a position in a list.
pub async fn delete_session_recap_pg(
    conn: &mut PgConnection,
    viewer: &Viewer,
    id: Uuid,
) -> GraphQLResult<bool> {
    let recap = load(conn, id).await?;
    if !viewer.runs_world_pg(conn, recap.world_id).await {
        return Err(only_the_gm());
    }
    refuse_if_paused_pg(conn, recap.world_id)
        .await
        .map_err(Error::from)?;
    sqlx::query!("DELETE FROM world_session_recaps WHERE id = $1", id)
        .execute(&mut *conn)
        .await
        .map_err(database)
        .map(|done| done.rows_affected() > 0)
}

/// The latest recap whose text links `lore_entry_id`.
pub async fn last_came_up_in_pg(
    conn: &mut PgConnection,
    lore_entry_id: Uuid,
) -> GraphQLResult<Option<SessionRecapRef>> {
    sqlx::query_as!(
        SessionRecapRef,
        "SELECT r.id, r.number, r.title
         FROM world_lore_links l
         INNER JOIN world_session_recaps r ON r.id = l.source_session_recap_id
         WHERE l.target_lore_entry_id = $1
         ORDER BY r.number DESC
         LIMIT 1",
        lore_entry_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)
}

pub async fn last_came_up_in(
    ctx: &Context<'_>,
    lore_entry_id: Uuid,
) -> GraphQLResult<Option<SessionRecapRef>> {
    let mut conn = connection(app_state(ctx)?).await?;
    last_came_up_in_pg(&mut conn, lore_entry_id).await
}

async fn recap_world(ctx: &Context<'_>, id: Uuid) -> GraphQLResult<Uuid> {
    let mut conn = connection(app_state(ctx)?).await?;
    load(&mut conn, id).await.map(|r| r.world_id)
}

#[derive(Default)]
pub struct LoreRecapsQuery;

#[Object]
impl LoreRecapsQuery {
    /// The world's session recaps, the latest first.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_session_recaps(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<SessionRecap>> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        crate::graphql::require_visible_world(
            app_state(ctx)?,
            viewer.user_id,
            viewer.is_admin,
            world_id,
        )
        .await?;
        let mut conn = connection(app_state(ctx)?).await?;
        world_session_recaps_pg(&mut conn, world_id).await
    }
}

#[derive(Default)]
pub struct LoreRecapsMutation;

#[Object]
impl LoreRecapsMutation {
    /// Write the recap of the next session. `[[links]]` to lore mark the
    /// entries it came up in. No secret blocks: every member reads it.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn create_session_recap(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        title: String,
        body: String,
        played_on: Option<NaiveDate>,
    ) -> GraphQLResult<SessionRecap> {
        authenticated_user(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        create_session_recap_pg(&mut conn, &viewer, world_id, &title, &body, played_on).await
    }

    /// Rewrite a session's recap. Its number stays.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn update_session_recap(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
        title: String,
        body: String,
        played_on: Option<NaiveDate>,
    ) -> GraphQLResult<SessionRecap> {
        authenticated_user(ctx)?;
        let world_id = recap_world(ctx, id).await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        update_session_recap_pg(&mut conn, &viewer, id, &title, &body, played_on).await
    }

    /// Delete a session's recap. The entries it linked keep their words.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_session_recap(&self, ctx: &Context<'_>, id: Uuid) -> GraphQLResult<bool> {
        authenticated_user(ctx)?;
        let world_id = recap_world(ctx, id).await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        delete_session_recap_pg(&mut conn, &viewer, id).await
    }
}

#[cfg(test)]
#[path = "lore_recaps_tests.rs"]
mod tests;
