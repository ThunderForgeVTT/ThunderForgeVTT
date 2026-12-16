//! Writing, organising and settling objectives (spec 106 US1, US3).
//!
//! Plain functions over a connection, each one transaction, so the domain
//! rules are tested without GraphQL. Who may call them is the caller's
//! question: every function here assumes the caller runs the world.

use crate::markdown::links::{LinkReader, LinkSource, extract_and_resolve, replace_links};
use chrono::Utc;
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::reveals::RevealTarget;
use crate::objectives::log::{self, Action, Step};
use crate::objectives::models::{Objective, ObjectiveTask};
use crate::schema::{
    scenes, world_actors, world_lore_entries, world_objective_tasks, world_objectives,
    world_reveals,
};

/// A refusal in words for the Game Master, or a database failure.
#[derive(Debug)]
pub struct Refusal(pub String);

impl From<diesel::result::Error> for Refusal {
    fn from(e: diesel::result::Error) -> Self {
        Refusal(format!("Failed to save: {e}"))
    }
}

/// Spec 109: the same words for a sqlx failure.
impl From<sqlx::Error> for Refusal {
    fn from(e: sqlx::Error) -> Self {
        Refusal(format!("Failed to save: {e}"))
    }
}

impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Refusal(message)
    }
}

impl From<&str> for Refusal {
    fn from(message: &str) -> Self {
        Refusal(message.to_string())
    }
}

pub type Outcome<T> = Result<T, Refusal>;

/// An objective's statuses as stored.
pub const ACTIVE: &str = "active";
pub const COMPLETED: &str = "completed";
pub const FAILED: &str = "failed";
/// A sub-task's.
pub const OPEN: &str = "open";
pub const CLEARED: &str = "cleared";

/// Spec 109: the sqlx path of every function here, beside the Diesel one
/// until that goes (T035).
#[path = "store_pg.rs"]
mod pg;
pub use pg::*;

/// What the Game Master writes for an objective.
#[derive(Debug, Clone, Default)]
pub struct ObjectiveDraft {
    pub title: String,
    pub body: String,
    pub giver_actor_id: Option<Uuid>,
    pub place_lore_entry_id: Option<Uuid>,
    pub place_scene_id: Option<Uuid>,
    pub tags: Vec<String>,
}

/// What the Game Master writes for a sub-task.
#[derive(Debug, Clone, Default)]
pub struct TaskDraft {
    pub title: String,
    pub body: String,
    pub optional: bool,
    pub hidden: bool,
}

/// Tags as stored: trimmed, lower-cased, once each, in the order written.
pub fn normalise_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag.trim().to_lowercase();
        if !tag.is_empty() && !out.contains(&tag) {
            out.push(tag);
        }
    }
    out
}

fn title_of(raw: &str) -> Outcome<String> {
    let title = raw.trim();
    if title.is_empty() {
        return Err("An objective needs a title".into());
    }
    Ok(title.to_string())
}

/// The world an objective is in.
pub fn world_of_objective(conn: &mut PgConnection, id: Uuid) -> QueryResult<Option<Uuid>> {
    world_objectives::table
        .find(id)
        .select(world_objectives::world_id)
        .first(conn)
        .optional()
}

/// The world and objective a sub-task is in.
pub fn world_of_task(conn: &mut PgConnection, id: Uuid) -> QueryResult<Option<(Uuid, Uuid)>> {
    world_objective_tasks::table
        .inner_join(world_objectives::table)
        .filter(world_objective_tasks::id.eq(id))
        .select((
            world_objectives::world_id,
            world_objective_tasks::objective_id,
        ))
        .first(conn)
        .optional()
}

/// For a reveal: the objective an objective or sub-task target belongs to,
/// if it is in `world_id`.
pub fn target_in_world(
    conn: &mut PgConnection,
    target: RevealTarget,
    target_id: Uuid,
    world_id: Uuid,
) -> QueryResult<Option<Uuid>> {
    Ok(match target {
        RevealTarget::Objective => world_of_objective(conn, target_id)?
            .filter(|w| *w == world_id)
            .map(|_| target_id),
        RevealTarget::ObjectiveTask => world_of_task(conn, target_id)?
            .filter(|(w, _)| *w == world_id)
            .map(|(_, objective)| objective),
        _ => None,
    })
}

/// [`world_of_objective`] through sqlx (spec 109).
pub async fn world_of_objective_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("SELECT world_id FROM world_objectives WHERE id = $1", id)
        .fetch_optional(conn)
        .await
}

/// [`world_of_task`] through sqlx (spec 109).
pub async fn world_of_task_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<(Uuid, Uuid)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT o.world_id, t.objective_id
         FROM world_objective_tasks AS t
         INNER JOIN world_objectives AS o ON o.id = t.objective_id
         WHERE t.id = $1",
        id
    )
    .fetch_optional(conn)
    .await?
    .map(|r| (r.world_id, r.objective_id)))
}

/// [`target_in_world`] through sqlx (spec 109).
pub async fn target_in_world_pg(
    conn: &mut sqlx::PgConnection,
    target: RevealTarget,
    target_id: Uuid,
    world_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    Ok(match target {
        RevealTarget::Objective => world_of_objective_pg(conn, target_id)
            .await?
            .filter(|w| *w == world_id)
            .map(|_| target_id),
        RevealTarget::ObjectiveTask => world_of_task_pg(conn, target_id)
            .await?
            .filter(|(w, _)| *w == world_id)
            .map(|(_, objective)| objective),
        _ => None,
    })
}

/// Objectives revealed to the party or to `actor_id`, for its log.
pub fn objectives_shown_to_actor(
    conn: &mut PgConnection,
    world_id: Uuid,
    actor_id: Uuid,
) -> QueryResult<Vec<Uuid>> {
    Ok(world_reveals::table
        .filter(world_reveals::world_id.eq(world_id))
        .filter(
            world_reveals::to_actor_id
                .is_null()
                .or(world_reveals::to_actor_id.eq(actor_id)),
        )
        .select(world_reveals::target_objective_id)
        .load::<Option<Uuid>>(conn)?
        .into_iter()
        .flatten()
        .collect())
}

fn check_draft(conn: &mut PgConnection, world_id: Uuid, draft: &ObjectiveDraft) -> Outcome<()> {
    if draft.place_lore_entry_id.is_some() && draft.place_scene_id.is_some() {
        return Err("An objective has one place: a lore entry or a scene".into());
    }
    if let Some(giver) = draft.giver_actor_id {
        let found = diesel::select(diesel::dsl::exists(
            world_actors::table
                .filter(world_actors::id.eq(giver))
                .filter(world_actors::world_id.eq(world_id)),
        ))
        .get_result::<bool>(conn)?;
        if !found {
            return Err("The giver is not a character of this world".into());
        }
    }
    if let Some(place) = draft.place_lore_entry_id {
        let found = diesel::select(diesel::dsl::exists(
            world_lore_entries::table
                .filter(world_lore_entries::id.eq(place))
                .filter(world_lore_entries::world_id.eq(world_id)),
        ))
        .get_result::<bool>(conn)?;
        if !found {
            return Err("The place is not a lore entry of this world".into());
        }
    }
    if let Some(place) = draft.place_scene_id {
        let found = diesel::select(diesel::dsl::exists(
            scenes::table
                .filter(scenes::scene_id.eq(place))
                .filter(scenes::world_id.eq(world_id)),
        ))
        .get_result::<bool>(conn)?;
        if !found {
            return Err("The place is not a scene of this world".into());
        }
    }
    Ok(())
}

pub fn load(conn: &mut PgConnection, id: Uuid) -> QueryResult<Objective> {
    world_objectives::table
        .find(id)
        .select(Objective::as_select())
        .first(conn)
}

fn tags_column(tags: Vec<String>) -> Vec<Option<String>> {
    tags.into_iter().map(Some).collect()
}

/// Spec 106 US7: stores the links of an objective's or a sub-task's text,
/// resolved as the Game Master who wrote it sees the world.
fn store_links(
    conn: &mut PgConnection,
    world_id: Uuid,
    source: LinkSource,
    body: &str,
) -> QueryResult<()> {
    let writer = LinkReader::game_master();
    let (_, links) = extract_and_resolve(conn, world_id, body, &writer)?;
    replace_links(conn, source, &links)
}

pub fn create(
    conn: &mut PgConnection,
    world_id: Uuid,
    by: Uuid,
    draft: ObjectiveDraft,
) -> Outcome<Objective> {
    conn.transaction(|conn| {
        let title = title_of(&draft.title)?;
        check_draft(conn, world_id, &draft)?;
        let next: Option<i32> = world_objectives::table
            .filter(world_objectives::world_id.eq(world_id))
            .select(diesel::dsl::max(world_objectives::position))
            .first(conn)?;
        let id = Uuid::now_v7();
        diesel::insert_into(world_objectives::table)
            .values((
                world_objectives::id.eq(id),
                world_objectives::world_id.eq(world_id),
                world_objectives::title.eq(&title),
                world_objectives::body.eq(&draft.body),
                world_objectives::giver_actor_id.eq(draft.giver_actor_id),
                world_objectives::place_lore_entry_id.eq(draft.place_lore_entry_id),
                world_objectives::place_scene_id.eq(draft.place_scene_id),
                world_objectives::tags.eq(tags_column(normalise_tags(&draft.tags))),
                world_objectives::position.eq(next.map_or(0, |n| n + 1)),
                world_objectives::created_by.eq(by),
                world_objectives::updated_by.eq(by),
            ))
            .execute(conn)?;
        store_links(conn, world_id, LinkSource::Objective(id), &draft.body)?;
        log::record(
            conn,
            Step {
                world_id,
                by,
                action: Action::Written,
                objective_id: Some(id),
                task_id: None,
                objective_title: title,
                task_title: None,
                detail: None,
                actor_ids: Vec::new(),
                to_party: false,
                grant_id: None,
            },
        )?;
        Ok(load(conn, id)?)
    })
}

pub fn update(
    conn: &mut PgConnection,
    id: Uuid,
    by: Uuid,
    draft: ObjectiveDraft,
) -> Outcome<Objective> {
    conn.transaction(|conn| {
        let world_id = world_of_objective(conn, id)?.ok_or("Objective not found")?;
        let title = title_of(&draft.title)?;
        check_draft(conn, world_id, &draft)?;
        diesel::update(world_objectives::table.find(id))
            .set((
                world_objectives::title.eq(&title),
                world_objectives::body.eq(&draft.body),
                world_objectives::giver_actor_id.eq(draft.giver_actor_id),
                world_objectives::place_lore_entry_id.eq(draft.place_lore_entry_id),
                world_objectives::place_scene_id.eq(draft.place_scene_id),
                world_objectives::tags.eq(tags_column(normalise_tags(&draft.tags))),
                world_objectives::updated_by.eq(by),
                world_objectives::updated_at.eq(Utc::now()),
            ))
            .execute(conn)?;
        store_links(conn, world_id, LinkSource::Objective(id), &draft.body)?;
        log::nudge(conn, world_id, by);
        Ok(load(conn, id)?)
    })
}

/// Deletes an objective. What it granted stays granted; its log stays, by
/// its title (spec edge case "A deleted objective").
pub fn delete(conn: &mut PgConnection, id: Uuid, by: Uuid) -> Outcome<bool> {
    conn.transaction(|conn| {
        let Some(objective) = world_objectives::table
            .find(id)
            .select(Objective::as_select())
            .first(conn)
            .optional()?
        else {
            return Ok(false);
        };
        log::record(
            conn,
            Step {
                world_id: objective.world_id,
                by,
                action: Action::Deleted,
                objective_id: Some(id),
                task_id: None,
                objective_title: objective.title,
                task_title: None,
                detail: None,
                actor_ids: Vec::new(),
                to_party: false,
                grant_id: None,
            },
        )?;
        diesel::delete(world_objectives::table.find(id)).execute(conn)?;
        Ok(true)
    })
}

/// Puts the listed objectives in that order; ones not listed keep their
/// places after them.
pub fn reorder(conn: &mut PgConnection, world_id: Uuid, by: Uuid, ids: &[Uuid]) -> Outcome<()> {
    conn.transaction(|conn| {
        let mut all: Vec<(Uuid, i32)> = world_objectives::table
            .filter(world_objectives::world_id.eq(world_id))
            .select((world_objectives::id, world_objectives::position))
            .order((world_objectives::position, world_objectives::created_at))
            .load(conn)?;
        if ids.iter().any(|id| !all.iter().any(|(a, _)| a == id)) {
            return Err("Objective not found".into());
        }
        all.retain(|(id, _)| !ids.contains(id));
        let order: Vec<Uuid> = ids
            .iter()
            .copied()
            .chain(all.into_iter().map(|(id, _)| id))
            .collect();
        for (position, id) in order.iter().enumerate() {
            diesel::update(world_objectives::table.find(id))
                .set(world_objectives::position.eq(position as i32))
                .execute(conn)?;
        }
        log::nudge(conn, world_id, by);
        Ok(())
    })
}

/// Narrowing a list (FR-004).
#[derive(Debug, Clone, Default)]
pub struct ListFilter {
    pub status: Option<String>,
    pub tag: Option<String>,
    pub search: Option<String>,
}

/// The world's objectives in the Game Master's order, narrowed by `filter`.
/// Visibility is the caller's: filter the result through the reader's sight.
pub fn list(
    conn: &mut PgConnection,
    world_id: Uuid,
    filter: &ListFilter,
) -> QueryResult<Vec<Objective>> {
    let mut query = world_objectives::table
        .filter(world_objectives::world_id.eq(world_id))
        .select(Objective::as_select())
        .order((world_objectives::position, world_objectives::created_at))
        .into_boxed();
    if let Some(status) = &filter.status {
        query = query.filter(world_objectives::status.eq(status.clone()));
    }
    if let Some(tag) = filter.tag.as_ref().map(|t| t.trim().to_lowercase())
        && !tag.is_empty()
    {
        query = query.filter(world_objectives::tags.contains(vec![Some(tag)]));
    }
    let mut rows: Vec<Objective> = query.load(conn)?;
    if let Some(words) = filter.search.as_ref().map(|s| s.trim().to_lowercase())
        && !words.is_empty()
    {
        let task_text: Vec<(Uuid, String, String)> = world_objective_tasks::table
            .filter(
                world_objective_tasks::objective_id
                    .eq_any(rows.iter().map(|o| o.id).collect::<Vec<_>>()),
            )
            .filter(world_objective_tasks::hidden.eq(false))
            .select((
                world_objective_tasks::objective_id,
                world_objective_tasks::title,
                world_objective_tasks::body,
            ))
            .load(conn)?;
        rows.retain(|o| {
            o.title.to_lowercase().contains(&words)
                || o.body.to_lowercase().contains(&words)
                || task_text.iter().any(|(id, title, body)| {
                    *id == o.id
                        && (title.to_lowercase().contains(&words)
                            || body.to_lowercase().contains(&words))
                })
        });
    }
    Ok(rows)
}

/// Sub-tasks of these objectives, in order.
pub fn tasks_of(
    conn: &mut PgConnection,
    objective_ids: &[Uuid],
) -> QueryResult<Vec<ObjectiveTask>> {
    world_objective_tasks::table
        .filter(world_objective_tasks::objective_id.eq_any(objective_ids))
        .select(ObjectiveTask::as_select())
        .order((
            world_objective_tasks::position,
            world_objective_tasks::created_at,
        ))
        .load(conn)
}

pub fn add_task(
    conn: &mut PgConnection,
    objective_id: Uuid,
    by: Uuid,
    draft: TaskDraft,
) -> Outcome<Uuid> {
    conn.transaction(|conn| {
        let world_id = world_of_objective(conn, objective_id)?.ok_or("Objective not found")?;
        let title = draft.title.trim().to_string();
        if title.is_empty() {
            return Err("A sub-task needs a title".into());
        }
        let next: Option<i32> = world_objective_tasks::table
            .filter(world_objective_tasks::objective_id.eq(objective_id))
            .select(diesel::dsl::max(world_objective_tasks::position))
            .first(conn)?;
        let id = Uuid::now_v7();
        diesel::insert_into(world_objective_tasks::table)
            .values((
                world_objective_tasks::id.eq(id),
                world_objective_tasks::objective_id.eq(objective_id),
                world_objective_tasks::title.eq(title),
                world_objective_tasks::body.eq(&draft.body),
                world_objective_tasks::optional.eq(draft.optional),
                world_objective_tasks::hidden.eq(draft.hidden),
                world_objective_tasks::position.eq(next.map_or(0, |n| n + 1)),
                world_objective_tasks::created_by.eq(by),
                world_objective_tasks::updated_by.eq(by),
            ))
            .execute(conn)?;
        store_links(conn, world_id, LinkSource::ObjectiveTask(id), &draft.body)?;
        log::nudge(conn, world_id, by);
        Ok(id)
    })
}

pub fn update_task(
    conn: &mut PgConnection,
    task_id: Uuid,
    by: Uuid,
    draft: TaskDraft,
) -> Outcome<Uuid> {
    conn.transaction(|conn| {
        let (world_id, objective_id) = world_of_task(conn, task_id)?.ok_or("Sub-task not found")?;
        let title = draft.title.trim().to_string();
        if title.is_empty() {
            return Err("A sub-task needs a title".into());
        }
        diesel::update(world_objective_tasks::table.find(task_id))
            .set((
                world_objective_tasks::title.eq(title),
                world_objective_tasks::body.eq(&draft.body),
                world_objective_tasks::optional.eq(draft.optional),
                world_objective_tasks::hidden.eq(draft.hidden),
                world_objective_tasks::updated_by.eq(by),
                world_objective_tasks::updated_at.eq(Utc::now()),
            ))
            .execute(conn)?;
        store_links(
            conn,
            world_id,
            LinkSource::ObjectiveTask(task_id),
            &draft.body,
        )?;
        log::nudge(conn, world_id, by);
        Ok(objective_id)
    })
}

pub fn delete_task(conn: &mut PgConnection, task_id: Uuid, by: Uuid) -> Outcome<Uuid> {
    conn.transaction(|conn| {
        let (world_id, objective_id) = world_of_task(conn, task_id)?.ok_or("Sub-task not found")?;
        diesel::delete(world_objective_tasks::table.find(task_id)).execute(conn)?;
        log::nudge(conn, world_id, by);
        Ok(objective_id)
    })
}

pub fn reorder_tasks(
    conn: &mut PgConnection,
    objective_id: Uuid,
    by: Uuid,
    ids: &[Uuid],
) -> Outcome<()> {
    conn.transaction(|conn| {
        let world_id = world_of_objective(conn, objective_id)?.ok_or("Objective not found")?;
        let mut all: Vec<Uuid> = world_objective_tasks::table
            .filter(world_objective_tasks::objective_id.eq(objective_id))
            .select(world_objective_tasks::id)
            .order((
                world_objective_tasks::position,
                world_objective_tasks::created_at,
            ))
            .load(conn)?;
        if ids.iter().any(|id| !all.contains(id)) {
            return Err("Sub-task not found".into());
        }
        all.retain(|id| !ids.contains(id));
        for (position, id) in ids.iter().chain(all.iter()).enumerate() {
            diesel::update(world_objective_tasks::table.find(id))
                .set(world_objective_tasks::position.eq(position as i32))
                .execute(conn)?;
        }
        log::nudge(conn, world_id, by);
        Ok(())
    })
}

/// Complete, fail or reopen an objective (FR-003, FR-014). Its sub-tasks
/// stay as they are (FR-015). Setting the status it already has changes
/// nothing and logs nothing.
pub fn set_status(conn: &mut PgConnection, id: Uuid, by: Uuid, status: &str) -> Outcome<Objective> {
    conn.transaction(|conn| {
        let objective = world_objectives::table
            .find(id)
            .select(Objective::as_select())
            .for_update()
            .first(conn)
            .optional()?
            .ok_or("Objective not found")?;
        if objective.status == status {
            return Ok(objective);
        }
        let action = match status {
            COMPLETED => Action::Completed,
            FAILED => Action::Failed,
            ACTIVE => Action::Reopened,
            _ => return Err("Unknown status".into()),
        };
        diesel::update(world_objectives::table.find(id))
            .set((
                world_objectives::status.eq(status),
                world_objectives::status_changed_at.eq(Some(Utc::now())),
                world_objectives::status_changed_by.eq(Some(by)),
                world_objectives::updated_by.eq(by),
                world_objectives::updated_at.eq(Utc::now()),
            ))
            .execute(conn)?;
        log::record(
            conn,
            Step {
                world_id: objective.world_id,
                by,
                action,
                objective_id: Some(id),
                task_id: None,
                objective_title: objective.title,
                task_title: None,
                detail: None,
                actor_ids: Vec::new(),
                to_party: false,
                grant_id: None,
            },
        )?;
        Ok(load(conn, id)?)
    })
}

/// Clear, fail or reopen a sub-task (FR-003, FR-014). For a hidden
/// sub-task, `show` decides whether it is shown to everyone who sees its
/// objective; absent, it is shown when cleared and kept hidden when failed
/// (FR-016). Returns the objective's id.
pub fn settle_task(
    conn: &mut PgConnection,
    task_id: Uuid,
    by: Uuid,
    status: &str,
    show: Option<bool>,
) -> Outcome<Uuid> {
    conn.transaction(|conn| {
        let task = world_objective_tasks::table
            .find(task_id)
            .select(ObjectiveTask::as_select())
            .for_update()
            .first(conn)
            .optional()?
            .ok_or("Sub-task not found")?;
        let world_id = world_of_objective(conn, task.objective_id)?.ok_or("Objective not found")?;
        let action = match status {
            CLEARED => Action::TaskCleared,
            FAILED => Action::TaskFailed,
            OPEN => Action::TaskReopened,
            _ => return Err("Unknown status".into()),
        };
        if task.hidden && status != OPEN && show.unwrap_or(status == CLEARED) {
            crate::graphql::reveals::reveal_sync(
                conn,
                world_id,
                by,
                RevealTarget::ObjectiveTask,
                task_id,
                &[],
            )?
            .map_err(|refusal| refusal.message())?;
        }
        if task.status == status {
            return Ok(task.objective_id);
        }
        diesel::update(world_objective_tasks::table.find(task_id))
            .set((
                world_objective_tasks::status.eq(status),
                world_objective_tasks::status_changed_at.eq(Some(Utc::now())),
                world_objective_tasks::status_changed_by.eq(Some(by)),
                world_objective_tasks::updated_by.eq(by),
                world_objective_tasks::updated_at.eq(Utc::now()),
            ))
            .execute(conn)?;
        let (objective_title, task_title) = log::titles(conn, task.objective_id, Some(task_id))?;
        log::record(
            conn,
            Step {
                world_id,
                by,
                action,
                objective_id: Some(task.objective_id),
                task_id: Some(task_id),
                objective_title,
                task_title,
                detail: None,
                actor_ids: Vec::new(),
                to_party: false,
                grant_id: None,
            },
        )?;
        Ok(task.objective_id)
    })
}
