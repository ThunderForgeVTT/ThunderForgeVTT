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
use crate::auth::world_membership::{is_dm_of_world, require_world_member};
use crate::graphql::objectives_types::{
    GraphQLObjective, GraphQLObjectiveStatus, GraphQLTaskStatus, ObjectiveInput,
    ObjectiveTaskInput, View, objectives_view,
};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::objectives::store::{self, ListFilter, Refusal};
use crate::play_pause::gate::refuse_if_paused;
use crate::state::AppState;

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
    let (user_id, is_admin) = (user.user_id, user.is_admin);
    if !is_admin {
        with_conn(state, move |conn| {
            require_world_member(conn, user_id, world_id)
                .map_err(|_| Error::new("You must be a member of this world"))
        })
        .await?;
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
    let dir = state.directories.systems_dir.clone();
    with_conn(state, move |conn| {
        let view = View::new(conn, viewer, world_id, &dir).map_err(db)?;
        let row = store::load(conn, objective_id).map_err(db)?;
        objectives_view(conn, &view, vec![row])
            .map_err(db)?
            .pop()
            .ok_or_else(not_found)
    })
    .await
}

pub(crate) async fn world_of_objective(ctx: &Context<'_>, id: Uuid) -> GraphQLResult<Uuid> {
    let state = app_state(ctx)?;
    with_conn(state, move |conn| {
        store::world_of_objective(conn, id)
            .map_err(db)?
            .ok_or_else(not_found)
    })
    .await
}

async fn world_of_task(ctx: &Context<'_>, id: Uuid) -> GraphQLResult<(Uuid, Uuid)> {
    let state = app_state(ctx)?;
    with_conn(state, move |conn| {
        store::world_of_task(conn, id)
            .map_err(db)?
            .ok_or_else(|| Error::new("Sub-task not found"))
    })
    .await
}

/// Runs a Game Master's write in `world_id`, refused while play is paused.
pub(crate) async fn write<T: Send + 'static>(
    ctx: &Context<'_>,
    world_id: Uuid,
    f: impl FnOnce(&mut PgConnection, Uuid) -> store::Outcome<T> + Send + 'static,
) -> GraphQLResult<T> {
    let by = game_master(ctx, world_id).await?;
    let state = app_state(ctx)?;
    with_conn(state, move |conn| {
        refuse_if_paused(conn, world_id).map_err(Error::from)?;
        f(conn, by).map_err(refused)
    })
    .await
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
        let dir = state.directories.systems_dir.clone();
        with_conn(state, move |conn| {
            let view = View::new(conn, viewer, world_id, &dir).map_err(db)?;
            let rows = store::list(conn, world_id, &filter).map_err(db)?;
            objectives_view(conn, &view, rows).map_err(db)
        })
        .await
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
        let dir = state.directories.systems_dir.clone();
        with_conn(state, move |conn| {
            if store::world_of_objective(conn, id).map_err(db)? != Some(world_id) {
                return Ok(None);
            }
            let view = View::new(conn, viewer, world_id, &dir).map_err(db)?;
            let row = store::load(conn, id).map_err(db)?;
            Ok(objectives_view(conn, &view, vec![row]).map_err(db)?.pop())
        })
        .await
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
        let dir = state.directories.systems_dir.clone();
        with_conn(state, move |conn| {
            let view = View::new(conn, viewer, world_id, &dir).map_err(db)?;
            let rows = store::list(conn, world_id, &ListFilter::default()).map_err(db)?;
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
        })
        .await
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
        let created = write(ctx, world_id, move |conn, by| {
            store::create(conn, world_id, by, draft)
        })
        .await?;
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
        write(ctx, world_id, move |conn, by| {
            store::update(conn, id, by, draft)
        })
        .await?;
        reread(ctx, world_id, id).await
    }

    /// Deletes an objective. What it granted stays granted, and its log
    /// stays by its title. False when it was not there.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_objective(&self, ctx: &Context<'_>, id: Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let world_id = with_conn(state, move |conn| {
            store::world_of_objective(conn, id).map_err(db)
        })
        .await?;
        let Some(world_id) = world_id else {
            return Ok(false);
        };
        write(ctx, world_id, move |conn, by| store::delete(conn, id, by)).await
    }

    /// Puts the listed objectives first, in that order.
    #[graphql(directive = mcp::apply("objectives:write".to_owned(), None))]
    async fn reorder_objectives(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        ids: Vec<Uuid>,
    ) -> GraphQLResult<Vec<GraphQLObjective>> {
        write(ctx, world_id, move |conn, by| {
            store::reorder(conn, world_id, by, &ids)
        })
        .await?;
        let viewer = viewer_for(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let dir = state.directories.systems_dir.clone();
        with_conn(state, move |conn| {
            let view = View::new(conn, viewer, world_id, &dir).map_err(db)?;
            let rows = store::list(conn, world_id, &ListFilter::default()).map_err(db)?;
            objectives_view(conn, &view, rows).map_err(db)
        })
        .await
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
        write(ctx, world_id, move |conn, by| {
            store::add_task(conn, objective_id, by, draft)
        })
        .await?;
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
        write(ctx, world_id, move |conn, by| {
            store::update_task(conn, task_id, by, draft)
        })
        .await?;
        reread(ctx, world_id, objective_id).await
    }

    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_objective_task(
        &self,
        ctx: &Context<'_>,
        task_id: Uuid,
    ) -> GraphQLResult<GraphQLObjective> {
        let (world_id, objective_id) = world_of_task(ctx, task_id).await?;
        write(ctx, world_id, move |conn, by| {
            store::delete_task(conn, task_id, by)
        })
        .await?;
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
        write(ctx, world_id, move |conn, by| {
            store::reorder_tasks(conn, objective_id, by, &ids)
        })
        .await?;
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
        write(ctx, world_id, move |conn, by| {
            store::set_status(conn, objective_id, by, status.as_db_str())
        })
        .await?;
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
        write(ctx, world_id, move |conn, by| {
            store::settle_task(conn, task_id, by, status.as_db_str(), show)
        })
        .await?;
        reread(ctx, world_id, objective_id).await
    }
}

#[cfg(test)]
#[path = "objectives_tests.rs"]
mod tests;
