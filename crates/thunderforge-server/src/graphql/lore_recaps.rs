//! Spec 108 US5 (FR-033): session recaps. The Game Master's account of each
//! session, numbered in order and read by every member, its `[[links]]`
//! stored like lore's so an entry can say the last session it came up in.
//! A reader sees a link only where they may see its target.

use async_graphql::{
    ComplexObject, Context, Error, ErrorExtensions, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::{NaiveDate, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::blocks::{Segment, segments};
use crate::markdown::links::{LinkReader, LinkSource, extract_and_resolve, replace_links};
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused;
use crate::schema::{world_lore_links, world_session_recaps};
use crate::state::AppState;

const MAX_TITLE_CHARS: usize = 200;
const MAX_BODY_CHARS: usize = 100_000;

/// One session's recap.
#[derive(SimpleObject, Debug, Clone, PartialEq, Queryable, Selectable)]
#[diesel(table_name = world_session_recaps)]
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
#[derive(SimpleObject, Debug, Clone, PartialEq, Queryable)]
pub struct SessionRecapRef {
    pub id: Uuid,
    pub number: i32,
    pub title: String,
}

fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

async fn blocking<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&mut PgConnection) -> GraphQLResult<T> + Send + 'static,
) -> GraphQLResult<T> {
    let mut conn = state.db_pool.get().map_err(database)?;
    tokio::task::spawn_blocking(move || f(&mut conn))
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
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
fn store_links(conn: &mut PgConnection, world_id: Uuid, id: Uuid, body: &str) -> QueryResult<()> {
    let (_, links) = extract_and_resolve(conn, world_id, body, &LinkReader::game_master())?;
    replace_links(conn, LinkSource::SessionRecap(id), &links)
}

fn load(conn: &mut PgConnection, id: Uuid) -> GraphQLResult<SessionRecap> {
    world_session_recaps::table
        .find(id)
        .select(SessionRecap::as_select())
        .first(conn)
        .optional()
        .map_err(database)?
        .ok_or_else(|| Error::new("No such recap"))
}

/// Testable core of `worldSessionRecaps`: the latest session first.
pub fn world_session_recaps_sync(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> GraphQLResult<Vec<SessionRecap>> {
    world_session_recaps::table
        .filter(world_session_recaps::world_id.eq(world_id))
        .order(world_session_recaps::number.desc())
        .select(SessionRecap::as_select())
        .load(conn)
        .map_err(database)
}

/// Testable core of `createSessionRecap`: numbered after the last.
pub fn create_session_recap_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
    title: &str,
    body: &str,
    played_on: Option<NaiveDate>,
) -> GraphQLResult<SessionRecap> {
    if !viewer.runs_world(conn, world_id) {
        return Err(only_the_gm());
    }
    refuse_if_paused(conn, world_id).map_err(Error::from)?;
    let (title, body) = tidy(title, body)?;
    conn.transaction(|conn| {
        let last: Option<i32> = world_session_recaps::table
            .filter(world_session_recaps::world_id.eq(world_id))
            .select(diesel::dsl::max(world_session_recaps::number))
            .first(conn)?;
        let id = Uuid::now_v7();
        let now = Utc::now().naive_utc();
        diesel::insert_into(world_session_recaps::table)
            .values((
                world_session_recaps::id.eq(id),
                world_session_recaps::world_id.eq(world_id),
                world_session_recaps::number.eq(last.unwrap_or(0) + 1),
                world_session_recaps::title.eq(&title),
                world_session_recaps::played_on.eq(played_on),
                world_session_recaps::body.eq(&body),
                world_session_recaps::created_by.eq(viewer.user_id),
                world_session_recaps::created_at.eq(now),
                world_session_recaps::updated_at.eq(now),
            ))
            .execute(conn)?;
        store_links(conn, world_id, id, &body)?;
        Ok::<_, diesel::result::Error>(id)
    })
    .map_err(database)
    .and_then(|id| load(conn, id))
}

/// Testable core of `updateSessionRecap`.
pub fn update_session_recap_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    id: Uuid,
    title: &str,
    body: &str,
    played_on: Option<NaiveDate>,
) -> GraphQLResult<SessionRecap> {
    let recap = load(conn, id)?;
    if !viewer.runs_world(conn, recap.world_id) {
        return Err(only_the_gm());
    }
    refuse_if_paused(conn, recap.world_id).map_err(Error::from)?;
    let (title, body) = tidy(title, body)?;
    conn.transaction(|conn| {
        diesel::update(world_session_recaps::table.find(id))
            .set((
                world_session_recaps::title.eq(&title),
                world_session_recaps::played_on.eq(played_on),
                world_session_recaps::body.eq(&body),
                world_session_recaps::updated_at.eq(Utc::now().naive_utc()),
            ))
            .execute(conn)?;
        store_links(conn, recap.world_id, id, &body)
    })
    .map_err(database)?;
    load(conn, id)
}

/// Testable core of `deleteSessionRecap`. The sessions after it keep
/// their numbers: a number is the session's, not a position in a list.
pub fn delete_session_recap_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    id: Uuid,
) -> GraphQLResult<bool> {
    let recap = load(conn, id)?;
    if !viewer.runs_world(conn, recap.world_id) {
        return Err(only_the_gm());
    }
    refuse_if_paused(conn, recap.world_id).map_err(Error::from)?;
    diesel::delete(world_session_recaps::table.find(id))
        .execute(conn)
        .map_err(database)
        .map(|n| n > 0)
}

/// The latest recap whose text links `lore_entry_id`.
pub fn last_came_up_in_sync(
    conn: &mut PgConnection,
    lore_entry_id: Uuid,
) -> GraphQLResult<Option<SessionRecapRef>> {
    world_lore_links::table
        .inner_join(
            world_session_recaps::table.on(world_session_recaps::id
                .nullable()
                .eq(world_lore_links::source_session_recap_id)),
        )
        .filter(world_lore_links::target_lore_entry_id.eq(lore_entry_id))
        .order(world_session_recaps::number.desc())
        .select((
            world_session_recaps::id,
            world_session_recaps::number,
            world_session_recaps::title,
        ))
        .first::<SessionRecapRef>(conn)
        .optional()
        .map_err(database)
}

pub async fn last_came_up_in(
    ctx: &Context<'_>,
    lore_entry_id: Uuid,
) -> GraphQLResult<Option<SessionRecapRef>> {
    blocking(app_state(ctx)?, move |conn| {
        last_came_up_in_sync(conn, lore_entry_id)
    })
    .await
}

async fn recap_world(ctx: &Context<'_>, id: Uuid) -> GraphQLResult<Uuid> {
    blocking(app_state(ctx)?, move |conn| {
        load(conn, id).map(|r| r.world_id)
    })
    .await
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
        blocking(app_state(ctx)?, move |conn| {
            world_session_recaps_sync(conn, world_id)
        })
        .await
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
        blocking(app_state(ctx)?, move |conn| {
            create_session_recap_sync(conn, &viewer, world_id, &title, &body, played_on)
        })
        .await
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
        blocking(app_state(ctx)?, move |conn| {
            update_session_recap_sync(conn, &viewer, id, &title, &body, played_on)
        })
        .await
    }

    /// Delete a session's recap. The entries it linked keep their words.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_session_recap(&self, ctx: &Context<'_>, id: Uuid) -> GraphQLResult<bool> {
        authenticated_user(ctx)?;
        let world_id = recap_world(ctx, id).await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        blocking(app_state(ctx)?, move |conn| {
            delete_session_recap_sync(conn, &viewer, id)
        })
        .await
    }
}

#[cfg(test)]
#[path = "lore_recaps_tests.rs"]
mod tests;
