//! Spec 106 US1 and US3: reading, writing and settling objectives.
//!
//! Reads are answered for the [`Viewer`] (spec 105 R6) through
//! `ObjectiveSight`: a player is given only what has been shown to them,
//! and an objective they may not see answers "not found". Every write is
//! the Game Master's, refused while play is paused, and recorded as a step
//! of the log with its world event (FR-026).

use async_graphql::{Context, Error, ErrorExtensions, Result as GraphQLResult};
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::viewer::{Viewer, viewer_for};
use crate::auth::world_membership::{is_dm_of_world, require_world_member_pg};
use crate::graphql::objectives_types::{
    GraphQLObjective, GraphQLObjectiveStatus, GraphQLTaskStatus, ObjectiveInput,
    ObjectiveTaskInput, View, objectives_view_pg,
};
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::links::LinkReader;
use crate::mcp::directive::mcp;
use crate::objectives::store::{self, ListFilter, Refusal};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

/// A Diesel connection for a closure, for `graphql/inventory_origins.rs`
/// (area E), which still reads through Diesel. TODO(109): goes with it.
pub(crate) async fn with_conn<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&mut PgConnection) -> GraphQLResult<T> + Send + 'static,
) -> GraphQLResult<T> {
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    tokio::task::spawn_blocking(move || f(&mut conn))
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
}

pub(crate) fn db(e: diesel::result::Error) -> Error {
    Error::new(format!("Failed to load objectives: {e}"))
}

/// [`db`] for a sqlx failure: the same words.
pub(crate) fn db_pg(e: sqlx::Error) -> Error {
    Error::new(format!("Failed to load objectives: {e}"))
}

/// A pooled sqlx connection, refused in the words `with_conn` used.
pub(crate) async fn conn_of(
    state: &AppState,
) -> GraphQLResult<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))
}

/// The reader's link view. Someone who runs the world sees every link;
/// anyone else's view is built by `LinkReader::for_viewer`, area C's and
/// still Diesel, on a Diesel connection of its own.
/// TODO(109): switch to area C's `LinkReader` twin when it lands (T031).
pub(crate) async fn link_reader(
    state: &AppState,
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    world_id: Uuid,
) -> GraphQLResult<LinkReader> {
    if viewer.runs_world_pg(conn, world_id).await {
        return Ok(LinkReader::game_master());
    }
    with_conn(state, move |conn| {
        LinkReader::for_viewer(conn, viewer, world_id).map_err(db)
    })
    .await
}

/// [`View::new_pg`] with its link reader: one reader's eyes on one world.
pub(crate) async fn view_pg(
    state: &AppState,
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    world_id: Uuid,
) -> GraphQLResult<View> {
    let reader = link_reader(state, &mut *conn, viewer, world_id).await?;
    View::new_pg(
        conn,
        viewer,
        world_id,
        &state.directories.systems_dir,
        reader,
    )
    .await
    .map_err(db_pg)
}

pub(crate) fn refused(refusal: Refusal) -> Error {
    Error::new(refusal.0)
}

pub(crate) fn not_found() -> Error {
    Error::new("Objective not found").extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
}

fn only_the_gm() -> Error {
    Error::new("Only the Game Master writes and settles objectives")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

/// The reader's view of a world they must be a member of.
pub(crate) async fn member_view(ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<Viewer> {
    let state = app_state(ctx)?;
    let user = authenticated_user(ctx)?;
    if !user.is_admin {
        let mut conn = conn_of(state).await?;
        require_world_member_pg(&mut conn, user.user_id, world_id)
            .await
            .map_err(|_| Error::new("You must be a member of this world"))?;
    }
    viewer_for(ctx, world_id).await
}

/// The caller, if they run `world_id`; refused otherwise.
pub(crate) async fn game_master(ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<Uuid> {
    let state = app_state(ctx)?;
    let user = authenticated_user(ctx)?;
    if !is_dm_of_world(state, user.user_id, user.is_admin, world_id).await? {
        return Err(only_the_gm());
    }
    Ok(user.user_id)
}

/// One objective for the caller, who has just changed it.
pub(crate) async fn reread(
    ctx: &Context<'_>,
    world_id: Uuid,
    objective_id: Uuid,
) -> GraphQLResult<GraphQLObjective> {
    let state = app_state(ctx)?;
    let viewer = viewer_for(ctx, world_id).await?;
    let mut conn = conn_of(state).await?;
    let view = view_pg(state, &mut conn, viewer, world_id).await?;
    let row = store::load_pg(&mut conn, objective_id)
        .await
        .map_err(db_pg)?;
    objectives_view_pg(&mut conn, &view, vec![row])
        .await
        .map_err(db_pg)?
        .pop()
        .ok_or_else(not_found)
}

pub(crate) async fn world_of_objective(ctx: &Context<'_>, id: Uuid) -> GraphQLResult<Uuid> {
    let state = app_state(ctx)?;
    let mut conn = conn_of(state).await?;
    store::world_of_objective_pg(&mut conn, id)
        .await
        .map_err(db_pg)?
        .ok_or_else(not_found)
}

async fn world_of_task(ctx: &Context<'_>, id: Uuid) -> GraphQLResult<(Uuid, Uuid)> {
    let state = app_state(ctx)?;
    let mut conn = conn_of(state).await?;
    store::world_of_task_pg(&mut conn, id)
        .await
        .map_err(db_pg)?
        .ok_or_else(|| Error::new("Sub-task not found"))
}

/// A Game Master's write in `world_id`, refused while play is paused: the
/// connection to write on and who writes. The caller runs the write and
/// turns its refusal into an error with [`refused`].
pub(crate) async fn writer(
    ctx: &Context<'_>,
    world_id: Uuid,
) -> GraphQLResult<(sqlx::pool::PoolConnection<sqlx::Postgres>, Uuid)> {
    let by = game_master(ctx, world_id).await?;
    let state = app_state(ctx)?;
    let mut conn = conn_of(state).await?;
    refuse_if_paused_pg(&mut conn, world_id)
        .await
        .map_err(Error::from)?;
    Ok((conn, by))
}

#[derive(Default)]
pub struct ObjectivesQuery;

#[async_graphql::Object]
impl ObjectivesQuery {
    /// Spec 106 (FR-004): the world's objectives the caller may see, in the
    /// Game Master's order, narrowed by status, tag and words.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_objectives(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        status: Option<GraphQLObjectiveStatus>,
        tag: Option<String>,
        search: Option<String>,
    ) -> GraphQLResult<Vec<GraphQLObjective>> {
        let viewer = member_view(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let filter = ListFilter {
            status: status.map(|s| s.as_db_str().to_string()),
            tag,
            search,
        };
        let mut conn = conn_of(state).await?;
        let view = view_pg(state, &mut conn, viewer, world_id).await?;
        let rows = store::list_pg(&mut conn, world_id, &filter)
            .await
            .map_err(db_pg)?;
        objectives_view_pg(&mut conn, &view, rows)
            .await
            .map_err(db_pg)
    }

    /// One objective, or "not found" when the caller may not see it.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn objective(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        id: Uuid,
    ) -> GraphQLResult<Option<GraphQLObjective>> {
        let viewer = member_view(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let mut conn = conn_of(state).await?;
        if store::world_of_objective_pg(&mut conn, id)
            .await
            .map_err(db_pg)?
            != Some(world_id)
        {
            return Ok(None);
        }
        let view = view_pg(state, &mut conn, viewer, world_id).await?;
        let row = store::load_pg(&mut conn, id).await.map_err(db_pg)?;
        Ok(objectives_view_pg(&mut conn, &view, vec![row])
            .await
            .map_err(db_pg)?
            .pop())
    }

    /// Tags on the objectives the caller may see, in use order.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn objective_tags(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<String>> {
        let viewer = member_view(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let mut conn = conn_of(state).await?;
        let view = view_pg(state, &mut conn, viewer, world_id).await?;
        let rows = store::list_pg(&mut conn, world_id, &ListFilter::default())
            .await
            .map_err(db_pg)?;
        let mut tags: Vec<String> = Vec::new();
        for row in rows.iter().filter(|o| view.sight.sees_objective(o.id)) {
            for tag in row.tag_list() {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
        tags.sort();
        Ok(tags)
    }
}

#[derive(Default)]
pub struct ObjectivesMutation;

#[async_graphql::Object]
impl ObjectivesMutation {
    /// Spec 106 (FR-001, FR-007): write an objective, hidden from players
    /// until it is shown.
    #[graphql(directive = mcp::apply("objectives:write".to_owned(), Some("objective".to_owned())))]
    async fn create_objective(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        input: ObjectiveInput,
    ) -> GraphQLResult<GraphQLObjective> {
        let draft = input.into();
        let (mut conn, by) = writer(ctx, world_id).await?;
        let created = store::create_pg(&mut conn, world_id, by, draft)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, created.id).await
    }

    #[graphql(directive = mcp::apply("objectives:write".to_owned(), Some("objective".to_owned())))]
    async fn update_objective(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
        input: ObjectiveInput,
    ) -> GraphQLResult<GraphQLObjective> {
        let world_id = world_of_objective(ctx, id).await?;
        let draft = input.into();
        let (mut conn, by) = writer(ctx, world_id).await?;
        store::update_pg(&mut conn, id, by, draft)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, id).await
    }

    /// Deletes an objective. What it granted stays granted, and its log
    /// stays by its title. False when it was not there.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_objective(&self, ctx: &Context<'_>, id: Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let world_id = {
            let mut conn = conn_of(state).await?;
            store::world_of_objective_pg(&mut conn, id)
                .await
                .map_err(db_pg)?
        };
        let Some(world_id) = world_id else {
            return Ok(false);
        };
        let (mut conn, by) = writer(ctx, world_id).await?;
        store::delete_pg(&mut conn, id, by).await.map_err(refused)
    }

    /// Puts the listed objectives first, in that order.
    #[graphql(directive = mcp::apply("objectives:write".to_owned(), None))]
    async fn reorder_objectives(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        ids: Vec<Uuid>,
    ) -> GraphQLResult<Vec<GraphQLObjective>> {
        let (mut conn, by) = writer(ctx, world_id).await?;
        store::reorder_pg(&mut conn, world_id, by, &ids)
            .await
            .map_err(refused)?;
        let viewer = viewer_for(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let view = view_pg(state, &mut conn, viewer, world_id).await?;
        let rows = store::list_pg(&mut conn, world_id, &ListFilter::default())
            .await
            .map_err(db_pg)?;
        objectives_view_pg(&mut conn, &view, rows)
            .await
            .map_err(db_pg)
    }

    #[graphql(directive = mcp::apply("objectives:write".to_owned(), Some("objective".to_owned())))]
    async fn add_objective_task(
        &self,
        ctx: &Context<'_>,
        objective_id: Uuid,
        input: ObjectiveTaskInput,
    ) -> GraphQLResult<GraphQLObjective> {
        let world_id = world_of_objective(ctx, objective_id).await?;
        let draft = input.into();
        let (mut conn, by) = writer(ctx, world_id).await?;
        store::add_task_pg(&mut conn, objective_id, by, draft)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, objective_id).await
    }

    #[graphql(directive = mcp::apply("objectives:write".to_owned(), Some("objective_task".to_owned())))]
    async fn update_objective_task(
        &self,
        ctx: &Context<'_>,
        task_id: Uuid,
        input: ObjectiveTaskInput,
    ) -> GraphQLResult<GraphQLObjective> {
        let (world_id, objective_id) = world_of_task(ctx, task_id).await?;
        let draft = input.into();
        let (mut conn, by) = writer(ctx, world_id).await?;
        store::update_task_pg(&mut conn, task_id, by, draft)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, objective_id).await
    }

    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_objective_task(
        &self,
        ctx: &Context<'_>,
        task_id: Uuid,
    ) -> GraphQLResult<GraphQLObjective> {
        let (world_id, objective_id) = world_of_task(ctx, task_id).await?;
        let (mut conn, by) = writer(ctx, world_id).await?;
        store::delete_task_pg(&mut conn, task_id, by)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, objective_id).await
    }

    #[graphql(directive = mcp::apply("objectives:write".to_owned(), None))]
    async fn reorder_objective_tasks(
        &self,
        ctx: &Context<'_>,
        objective_id: Uuid,
        ids: Vec<Uuid>,
    ) -> GraphQLResult<GraphQLObjective> {
        let world_id = world_of_objective(ctx, objective_id).await?;
        let (mut conn, by) = writer(ctx, world_id).await?;
        store::reorder_tasks_pg(&mut conn, objective_id, by, &ids)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, objective_id).await
    }

    /// Spec 106 (FR-014): complete, fail or reopen (`ACTIVE`) an objective.
    /// The Game Master's alone; its sub-tasks stay as they are.
    async fn set_objective_status(
        &self,
        ctx: &Context<'_>,
        objective_id: Uuid,
        status: GraphQLObjectiveStatus,
    ) -> GraphQLResult<GraphQLObjective> {
        let world_id = world_of_objective(ctx, objective_id).await?;
        let (mut conn, by) = writer(ctx, world_id).await?;
        store::set_status_pg(&mut conn, objective_id, by, status.as_db_str())
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, objective_id).await
    }

    /// Spec 106 (FR-014, FR-016): clear, fail or reopen (`OPEN`) a sub-task.
    /// For a hidden one, `show` says whether players who see its objective
    /// now see it; absent, it is shown when cleared and kept hidden when
    /// failed.
    async fn settle_objective_task(
        &self,
        ctx: &Context<'_>,
        task_id: Uuid,
        status: GraphQLTaskStatus,
        show: Option<bool>,
    ) -> GraphQLResult<GraphQLObjective> {
        let (world_id, objective_id) = world_of_task(ctx, task_id).await?;
        let (mut conn, by) = writer(ctx, world_id).await?;
        store::settle_task_pg(&mut conn, task_id, by, status.as_db_str(), show)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, objective_id).await
    }
}

#[cfg(test)]
#[path = "objectives_tests.rs"]
mod tests;
