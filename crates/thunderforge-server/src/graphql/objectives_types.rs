//! The API's shape of spec 106's objectives (contracts/graphql.md).
//!
//! Every value is built for one reader: [`View`] holds their sight of the
//! world's objectives and of its other hidden things, and [`objective_view`]
//! leaves out what they may not see before anything reaches the response.

use std::collections::HashSet;
use std::sync::Arc;

use async_graphql::{Enum, InputObject, SimpleObject};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use crate::graphql::rewards_types::{
    GraphQLPlannedReward, GraphQLRewardGrant, grants_view, grants_view_pg, planned_view,
    planned_view_pg,
};
use crate::objectives::manifest::{SystemRewards, rewards_for_system};

use crate::auth::objective_visibility::ObjectiveSight;
use crate::auth::reveals::RevealTarget;
use crate::auth::viewer::Viewer;
use crate::graphql::backlinks::{GraphQLBacklink, LinkKind};
use crate::graphql::reveals::{GraphQLReveal, reveals_of_sync};
use crate::markdown::links::{LinkReader, LinkTarget, Written, render_links};
use crate::objectives::models::{Objective, ObjectiveTask};
use crate::objectives::store;
use crate::schema::{scenes, world_actors, world_lore_entries};

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[graphql(name = "ObjectiveStatus")]
pub enum GraphQLObjectiveStatus {
    Active,
    Completed,
    Failed,
}

impl GraphQLObjectiveStatus {
    pub fn as_db_str(self) -> &'static str {
        match self {
            GraphQLObjectiveStatus::Active => store::ACTIVE,
            GraphQLObjectiveStatus::Completed => store::COMPLETED,
            GraphQLObjectiveStatus::Failed => store::FAILED,
        }
    }

    fn from_db(value: &str) -> Self {
        match value {
            store::COMPLETED => GraphQLObjectiveStatus::Completed,
            store::FAILED => GraphQLObjectiveStatus::Failed,
            _ => GraphQLObjectiveStatus::Active,
        }
    }
}

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[graphql(name = "ObjectiveTaskStatus")]
pub enum GraphQLTaskStatus {
    Open,
    Cleared,
    Failed,
}

impl GraphQLTaskStatus {
    pub fn as_db_str(self) -> &'static str {
        match self {
            GraphQLTaskStatus::Open => store::OPEN,
            GraphQLTaskStatus::Cleared => store::CLEARED,
            GraphQLTaskStatus::Failed => store::FAILED,
        }
    }

    fn from_db(value: &str) -> Self {
        match value {
            store::CLEARED => GraphQLTaskStatus::Cleared,
            store::FAILED => GraphQLTaskStatus::Failed,
            _ => GraphQLTaskStatus::Open,
        }
    }
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "ObjectiveTask", complex)]
pub struct GraphQLObjectiveTask {
    pub id: Uuid,
    pub objective_id: Uuid,
    pub title: String,
    pub body: String,
    pub body_html: String,
    pub optional: bool,
    /// Always false for a player: what they see is not hidden from them.
    pub hidden: bool,
    pub status: GraphQLTaskStatus,
    pub status_changed_at: Option<DateTime<Utc>>,
    pub position: i32,
    /// Its reveals, for whoever runs the world; empty for anyone else.
    pub shown_to: Vec<GraphQLReveal>,
    /// Shown to the reader's character alone.
    pub secret: bool,
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "Objective", complex)]
pub struct GraphQLObjective {
    pub id: Uuid,
    pub world_id: Uuid,
    pub title: String,
    pub body: String,
    pub body_html: String,
    /// Null when unset, or when the reader may not see the giver.
    pub giver: Option<GraphQLBacklink>,
    /// A lore entry or a scene, by the same rule.
    pub place: Option<GraphQLBacklink>,
    pub status: GraphQLObjectiveStatus,
    pub status_changed_at: Option<DateTime<Utc>>,
    pub tags: Vec<String>,
    pub position: i32,
    /// Only the sub-tasks the reader may see.
    pub tasks: Vec<GraphQLObjectiveTask>,
    pub shown_to: Vec<GraphQLReveal>,
    pub secret: bool,
    /// The Game Master: all. A player: those marked known and not yet
    /// granted, on what they can see (FR-025).
    pub rewards: Vec<GraphQLPlannedReward>,
    /// The Game Master: all. A player: those their characters received,
    /// with only their characters' receipts.
    pub grants: Vec<GraphQLRewardGrant>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(InputObject, Debug, Clone)]
pub struct ObjectiveInput {
    pub title: String,
    pub body: Option<String>,
    pub giver_actor_id: Option<Uuid>,
    pub place_lore_entry_id: Option<Uuid>,
    pub place_scene_id: Option<Uuid>,
    pub tags: Option<Vec<String>>,
}

impl From<ObjectiveInput> for store::ObjectiveDraft {
    fn from(input: ObjectiveInput) -> Self {
        store::ObjectiveDraft {
            title: input.title,
            body: input.body.unwrap_or_default(),
            giver_actor_id: input.giver_actor_id,
            place_lore_entry_id: input.place_lore_entry_id,
            place_scene_id: input.place_scene_id,
            tags: input.tags.unwrap_or_default(),
        }
    }
}

#[derive(InputObject, Debug, Clone)]
pub struct ObjectiveTaskInput {
    pub title: String,
    pub body: Option<String>,
    pub optional: Option<bool>,
    pub hidden: Option<bool>,
}

impl From<ObjectiveTaskInput> for store::TaskDraft {
    fn from(input: ObjectiveTaskInput) -> Self {
        store::TaskDraft {
            title: input.title,
            body: input.body.unwrap_or_default(),
            optional: input.optional.unwrap_or(false),
            hidden: input.hidden.unwrap_or(false),
        }
    }
}

/// One reader's eyes on one world, built once per request.
pub struct View {
    pub world_id: Uuid,
    pub viewer: Viewer,
    pub sight: ObjectiveSight,
    pub reader: LinkReader,
    /// The characters a player holds; empty for whoever runs the world.
    pub held: HashSet<Uuid>,
    /// What the world's game system lets a Game Master grant as a number.
    pub units: Arc<SystemRewards>,
}

impl View {
    pub fn new(
        conn: &mut PgConnection,
        viewer: Viewer,
        world_id: Uuid,
        systems_dir: &str,
    ) -> QueryResult<Self> {
        let sight = ObjectiveSight::for_viewer(conn, viewer, world_id)?;
        let held = if sight.runs_world() {
            HashSet::new()
        } else {
            crate::auth::npc_visibility::held_in_world(conn, viewer.user_id, world_id)?
        };
        let units = match crate::world_system_settings::system_of_world(conn, world_id)? {
            Some(system) => rewards_for_system(systems_dir, &system),
            None => Arc::new(SystemRewards::default()),
        };
        Ok(View {
            world_id,
            viewer,
            sight,
            reader: LinkReader::for_viewer(conn, viewer, world_id)?,
            held,
            units,
        })
    }

    pub fn runs_world(&self) -> bool {
        self.sight.runs_world()
    }
}

/// Markdown with links, for this reader. Only those who run a world write
/// its objectives, so a link resolves in the Game Master's view and shows
/// only if the reader may see where it leads (spec 105 R8).
pub fn render(conn: &mut PgConnection, view: &View, markdown: &str) -> QueryResult<String> {
    if markdown.trim().is_empty() {
        return Ok(String::new());
    }
    let writer = LinkReader::game_master();
    render_links(
        conn,
        view.world_id,
        markdown,
        Written::By(&writer),
        &view.reader,
        view.runs_world(),
    )
}

fn link_if_seen(
    conn: &mut PgConnection,
    view: &View,
    target: LinkTarget,
) -> QueryResult<Option<GraphQLBacklink>> {
    if view.reader.sees(conn, target)? != Some(true) {
        return Ok(None);
    }
    let (kind, id, title) = match target {
        LinkTarget::Actor(id) => (
            LinkKind::Actor,
            id,
            world_actors::table
                .find(id)
                .select(world_actors::label)
                .first::<String>(conn)?,
        ),
        LinkTarget::LoreEntry(id) => (
            LinkKind::LoreEntry,
            id,
            world_lore_entries::table
                .find(id)
                .select(world_lore_entries::title)
                .first::<String>(conn)?,
        ),
        LinkTarget::Scene(id) => (
            LinkKind::Scene,
            id,
            scenes::table
                .find(id)
                .select(scenes::name)
                .first::<String>(conn)?,
        ),
        _ => return Ok(None),
    };
    Ok(Some(GraphQLBacklink {
        kind,
        id,
        title,
        href: target.href(view.world_id),
    }))
}

fn task_view(
    conn: &mut PgConnection,
    view: &View,
    task: ObjectiveTask,
) -> QueryResult<GraphQLObjectiveTask> {
    let shown_to = if view.runs_world() {
        reveals_of_sync(conn, RevealTarget::ObjectiveTask, task.id)?
    } else {
        Vec::new()
    };
    Ok(GraphQLObjectiveTask {
        id: task.id,
        objective_id: task.objective_id,
        body_html: render(conn, view, &task.body)?,
        title: task.title,
        body: task.body,
        optional: task.optional,
        hidden: task.hidden && view.runs_world(),
        status: GraphQLTaskStatus::from_db(&task.status),
        status_changed_at: task.status_changed_at,
        position: task.position,
        shown_to,
        secret: view.sight.secret_task(task.id),
    })
}

/// `objective` as `view` may read it, with the sub-tasks among `tasks`
/// that are its and that the reader may see. The caller has checked the
/// reader sees the objective itself.
pub fn objective_view(
    conn: &mut PgConnection,
    view: &View,
    objective: Objective,
    tasks: &[ObjectiveTask],
) -> QueryResult<GraphQLObjective> {
    let mut visible_tasks = Vec::new();
    for task in tasks.iter().filter(|t| t.objective_id == objective.id) {
        if view.sight.sees_task(objective.id, task.id, task.hidden) {
            visible_tasks.push(task_view(conn, view, task.clone())?);
        }
    }
    let giver = match objective.giver_actor_id {
        Some(id) => link_if_seen(conn, view, LinkTarget::Actor(id))?,
        None => None,
    };
    let place = match (objective.place_lore_entry_id, objective.place_scene_id) {
        (Some(id), _) => link_if_seen(conn, view, LinkTarget::LoreEntry(id))?,
        (_, Some(id)) => link_if_seen(conn, view, LinkTarget::Scene(id))?,
        _ => None,
    };
    let shown_to = if view.runs_world() {
        reveals_of_sync(conn, RevealTarget::Objective, objective.id)?
    } else {
        Vec::new()
    };
    let tags = objective.tag_list();
    let task_ids: Vec<Uuid> = visible_tasks.iter().map(|t| t.id).collect();
    let rewards = planned_view(conn, view, objective.id, &task_ids)?;
    let grants = grants_view(conn, view, objective.id)?;
    Ok(GraphQLObjective {
        rewards,
        grants,
        id: objective.id,
        world_id: objective.world_id,
        body_html: render(conn, view, &objective.body)?,
        title: objective.title,
        body: objective.body,
        giver,
        place,
        status: GraphQLObjectiveStatus::from_db(&objective.status),
        status_changed_at: objective.status_changed_at,
        tags,
        position: objective.position,
        tasks: visible_tasks,
        shown_to,
        secret: view.sight.secret_objective(objective.id),
        created_at: objective.created_at,
        updated_at: objective.updated_at,
    })
}

/// Every objective of `rows` the reader may see, as they may see it.
pub fn objectives_view(
    conn: &mut PgConnection,
    view: &View,
    rows: Vec<Objective>,
) -> QueryResult<Vec<GraphQLObjective>> {
    let rows: Vec<Objective> = rows
        .into_iter()
        .filter(|o| view.sight.sees_objective(o.id))
        .collect();
    let ids: Vec<Uuid> = rows.iter().map(|o| o.id).collect();
    let tasks = store::tasks_of(conn, &ids)?;
    rows.into_iter()
        .map(|o| objective_view(conn, view, o, &tasks))
        .collect()
}

// Spec 109: the views through sqlx, beside the Diesel ones until those go.

impl View {
    /// [`View::new`] through sqlx. The link reader is the caller's: it is
    /// area C's and has no sqlx twin yet (`graphql::objectives::view_pg`
    /// builds one). TODO(109): build it here when area C's twin lands.
    pub async fn new_pg(
        conn: &mut sqlx::PgConnection,
        viewer: Viewer,
        world_id: Uuid,
        systems_dir: &str,
        reader: LinkReader,
    ) -> Result<Self, sqlx::Error> {
        let sight = ObjectiveSight::for_viewer_pg(&mut *conn, viewer, world_id).await?;
        let held = if sight.runs_world() {
            HashSet::new()
        } else {
            crate::auth::npc_visibility::held_in_world_pg(&mut *conn, viewer.user_id, world_id)
                .await?
        };
        let units =
            match crate::world_system_settings::system_of_world_pg(&mut *conn, world_id).await? {
                Some(system) => rewards_for_system(systems_dir, &system),
                None => Arc::new(SystemRewards::default()),
            };
        Ok(View {
            world_id,
            viewer,
            sight,
            reader,
            held,
            units,
        })
    }
}

/// [`render`] through sqlx.
pub async fn render_pg(
    conn: &mut sqlx::PgConnection,
    view: &View,
    markdown: &str,
) -> Result<String, sqlx::Error> {
    if markdown.trim().is_empty() {
        return Ok(String::new());
    }
    let writer = LinkReader::game_master();
    crate::objectives::links_pg::render_links_by_pg(
        conn,
        view.world_id,
        markdown,
        &writer,
        &view.reader,
        view.runs_world(),
    )
    .await
}

async fn link_if_seen_pg(
    conn: &mut sqlx::PgConnection,
    view: &View,
    target: LinkTarget,
) -> Result<Option<GraphQLBacklink>, sqlx::Error> {
    if crate::objectives::links_pg::sees_pg(&view.reader, &mut *conn, target).await? != Some(true) {
        return Ok(None);
    }
    let (kind, id, title) = match target {
        LinkTarget::Actor(id) => (
            LinkKind::Actor,
            id,
            sqlx::query_scalar!("SELECT label FROM world_actors WHERE id = $1", id)
                .fetch_one(&mut *conn)
                .await?,
        ),
        LinkTarget::LoreEntry(id) => (
            LinkKind::LoreEntry,
            id,
            sqlx::query_scalar!("SELECT title FROM world_lore_entries WHERE id = $1", id)
                .fetch_one(&mut *conn)
                .await?,
        ),
        LinkTarget::Scene(id) => (
            LinkKind::Scene,
            id,
            sqlx::query_scalar!("SELECT name FROM scenes WHERE scene_id = $1", id)
                .fetch_one(&mut *conn)
                .await?,
        ),
        _ => return Ok(None),
    };
    Ok(Some(GraphQLBacklink {
        kind,
        id,
        title,
        href: target.href(view.world_id),
    }))
}

async fn task_view_pg(
    conn: &mut sqlx::PgConnection,
    view: &View,
    task: ObjectiveTask,
) -> Result<GraphQLObjectiveTask, sqlx::Error> {
    let shown_to = if view.runs_world() {
        crate::graphql::reveals::reveals_of(&mut *conn, RevealTarget::ObjectiveTask, task.id)
            .await?
    } else {
        Vec::new()
    };
    Ok(GraphQLObjectiveTask {
        id: task.id,
        objective_id: task.objective_id,
        body_html: render_pg(&mut *conn, view, &task.body).await?,
        title: task.title,
        body: task.body,
        optional: task.optional,
        hidden: task.hidden && view.runs_world(),
        status: GraphQLTaskStatus::from_db(&task.status),
        status_changed_at: task.status_changed_at,
        position: task.position,
        shown_to,
        secret: view.sight.secret_task(task.id),
    })
}

/// [`objective_view`] through sqlx.
pub async fn objective_view_pg(
    conn: &mut sqlx::PgConnection,
    view: &View,
    objective: Objective,
    tasks: &[ObjectiveTask],
) -> Result<GraphQLObjective, sqlx::Error> {
    let mut visible_tasks = Vec::new();
    for task in tasks.iter().filter(|t| t.objective_id == objective.id) {
        if view.sight.sees_task(objective.id, task.id, task.hidden) {
            visible_tasks.push(task_view_pg(&mut *conn, view, task.clone()).await?);
        }
    }
    let giver = match objective.giver_actor_id {
        Some(id) => link_if_seen_pg(&mut *conn, view, LinkTarget::Actor(id)).await?,
        None => None,
    };
    let place = match (objective.place_lore_entry_id, objective.place_scene_id) {
        (Some(id), _) => link_if_seen_pg(&mut *conn, view, LinkTarget::LoreEntry(id)).await?,
        (_, Some(id)) => link_if_seen_pg(&mut *conn, view, LinkTarget::Scene(id)).await?,
        _ => None,
    };
    let shown_to = if view.runs_world() {
        crate::graphql::reveals::reveals_of(&mut *conn, RevealTarget::Objective, objective.id)
            .await?
    } else {
        Vec::new()
    };
    let tags = objective.tag_list();
    let task_ids: Vec<Uuid> = visible_tasks.iter().map(|t| t.id).collect();
    let rewards = planned_view_pg(&mut *conn, view, objective.id, &task_ids).await?;
    let grants = grants_view_pg(&mut *conn, view, objective.id).await?;
    Ok(GraphQLObjective {
        rewards,
        grants,
        id: objective.id,
        world_id: objective.world_id,
        body_html: render_pg(&mut *conn, view, &objective.body).await?,
        title: objective.title,
        body: objective.body,
        giver,
        place,
        status: GraphQLObjectiveStatus::from_db(&objective.status),
        status_changed_at: objective.status_changed_at,
        tags,
        position: objective.position,
        tasks: visible_tasks,
        shown_to,
        secret: view.sight.secret_objective(objective.id),
        created_at: objective.created_at,
        updated_at: objective.updated_at,
    })
}

/// [`objectives_view`] through sqlx.
pub async fn objectives_view_pg(
    conn: &mut sqlx::PgConnection,
    view: &View,
    rows: Vec<Objective>,
) -> Result<Vec<GraphQLObjective>, sqlx::Error> {
    let rows: Vec<Objective> = rows
        .into_iter()
        .filter(|o| view.sight.sees_objective(o.id))
        .collect();
    let ids: Vec<Uuid> = rows.iter().map(|o| o.id).collect();
    let tasks = store::tasks_of_pg(&mut *conn, &ids).await?;
    let mut out = Vec::new();
    for o in rows {
        out.push(objective_view_pg(&mut *conn, view, o, &tasks).await?);
    }
    Ok(out)
}

#[async_graphql::ComplexObject]
impl GraphQLObjectiveTask {
    /// Written through an AI assistant connection, if it was (spec 107).
    async fn ai_assisted(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Option<crate::mcp::ai_tag::AiAssistedTag>> {
        crate::mcp::ai_tag::ai_assisted(ctx, crate::mcp::provenance::Kind::ObjectiveTask, self.id)
            .await
    }
}

#[async_graphql::ComplexObject]
impl GraphQLObjective {
    /// Written through an AI assistant connection, if it was (spec 107).
    async fn ai_assisted(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Option<crate::mcp::ai_tag::AiAssistedTag>> {
        crate::mcp::ai_tag::ai_assisted(ctx, crate::mcp::provenance::Kind::Objective, self.id).await
    }
}
