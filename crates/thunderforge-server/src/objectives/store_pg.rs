//! The store's writes and reads, each write in one transaction.

use chrono::Utc;
use sqlx::{Connection, PgConnection};
use uuid::Uuid;

use super::{
    ACTIVE, CLEARED, COMPLETED, FAILED, ListFilter, OPEN, ObjectiveDraft, Outcome, TaskDraft,
    normalise_tags, title_of, world_of_objective_pg, world_of_task_pg,
};
use crate::auth::reveals::RevealTarget;
use crate::markdown::links::{LinkReader, LinkSource, extract_and_resolve_pg, replace_links_pg};
use crate::objectives::log::{self, Action, Step};
use crate::objectives::models::{Objective, ObjectiveTask};

/// Objectives revealed to the party or to `actor_id`, for its log.
pub async fn objectives_shown_to_actor_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    Ok(sqlx::query_scalar!(
        "SELECT target_objective_id FROM world_reveals
         WHERE world_id = $1 AND (to_actor_id IS NULL OR to_actor_id = $2)",
        world_id,
        actor_id,
    )
    .fetch_all(conn)
    .await?
    .into_iter()
    .flatten()
    .collect())
}

async fn check_draft_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    draft: &ObjectiveDraft,
) -> Outcome<()> {
    if draft.place_lore_entry_id.is_some() && draft.place_scene_id.is_some() {
        return Err("An objective has one place: a lore entry or a scene".into());
    }
    if let Some(giver) = draft.giver_actor_id {
        let found = sqlx::query_scalar!(
            "SELECT EXISTS (SELECT 1 FROM world_actors WHERE id = $1 AND world_id = $2) AS \"e!\"",
            giver,
            world_id,
        )
        .fetch_one(&mut *conn)
        .await?;
        if !found {
            return Err("The giver is not a character of this world".into());
        }
    }
    if let Some(place) = draft.place_lore_entry_id {
        let found = sqlx::query_scalar!(
            "SELECT EXISTS (SELECT 1 FROM world_lore_entries WHERE id = $1 AND world_id = $2) AS \"e!\"",
            place,
            world_id,
        )
        .fetch_one(&mut *conn)
        .await?;
        if !found {
            return Err("The place is not a lore entry of this world".into());
        }
    }
    if let Some(place) = draft.place_scene_id {
        let found = sqlx::query_scalar!(
            "SELECT EXISTS (SELECT 1 FROM scenes WHERE scene_id = $1 AND world_id = $2) AS \"e!\"",
            place,
            world_id,
        )
        .fetch_one(&mut *conn)
        .await?;
        if !found {
            return Err("The place is not a scene of this world".into());
        }
    }
    Ok(())
}

/// One objective by id.
pub async fn load_pg(conn: &mut PgConnection, id: Uuid) -> Result<Objective, sqlx::Error> {
    sqlx::query_as!(
        Objective,
        r#"SELECT id, world_id, title, body, giver_actor_id, place_lore_entry_id, place_scene_id,
                  status, status_changed_at, status_changed_by,
                  tags AS "tags: Vec<Option<String>>", position, created_by, updated_by,
                  created_at, updated_at
           FROM world_objectives WHERE id = $1"#,
        id
    )
    .fetch_one(conn)
    .await
}

/// `store_links`: the links of an objective's or a sub-task's text,
/// resolved as the Game Master who wrote it sees the world.
async fn store_links_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    source: LinkSource,
    body: &str,
) -> Result<(), sqlx::Error> {
    let writer = LinkReader::game_master();
    let (_, links) = extract_and_resolve_pg(&mut *conn, world_id, body, &writer).await?;
    replace_links_pg(conn, source, &links).await
}

/// Writes a new objective, last in the world's order, with its links and
/// the log step for it.
pub async fn create_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    by: Uuid,
    draft: ObjectiveDraft,
) -> Outcome<Objective> {
    let mut tx = conn.begin().await?;
    let title = title_of(&draft.title)?;
    check_draft_pg(&mut tx, world_id, &draft).await?;
    let next = sqlx::query_scalar!(
        "SELECT MAX(position) FROM world_objectives WHERE world_id = $1",
        world_id
    )
    .fetch_one(&mut *tx)
    .await?;
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_objectives (id, world_id, title, body, giver_actor_id,
             place_lore_entry_id, place_scene_id, tags, position, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)",
        id,
        world_id,
        title,
        draft.body,
        draft.giver_actor_id,
        draft.place_lore_entry_id,
        draft.place_scene_id,
        &normalise_tags(&draft.tags),
        next.map_or(0, |n| n + 1),
        by,
    )
    .execute(&mut *tx)
    .await?;
    store_links_pg(&mut tx, world_id, LinkSource::Objective(id), &draft.body).await?;
    log::record_pg(
        &mut tx,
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
    )
    .await?;
    let objective = load_pg(&mut tx, id).await?;
    tx.commit().await?;
    Ok(objective)
}

/// Rewrites an objective's text, giver, place and tags.
pub async fn update_pg(
    conn: &mut PgConnection,
    id: Uuid,
    by: Uuid,
    draft: ObjectiveDraft,
) -> Outcome<Objective> {
    let mut tx = conn.begin().await?;
    let world_id = world_of_objective_pg(&mut tx, id)
        .await?
        .ok_or("Objective not found")?;
    let title = title_of(&draft.title)?;
    check_draft_pg(&mut tx, world_id, &draft).await?;
    sqlx::query!(
        "UPDATE world_objectives SET title = $2, body = $3, giver_actor_id = $4,
             place_lore_entry_id = $5, place_scene_id = $6, tags = $7, updated_by = $8,
             updated_at = $9
         WHERE id = $1",
        id,
        title,
        draft.body,
        draft.giver_actor_id,
        draft.place_lore_entry_id,
        draft.place_scene_id,
        &normalise_tags(&draft.tags),
        by,
        Utc::now(),
    )
    .execute(&mut *tx)
    .await?;
    store_links_pg(&mut tx, world_id, LinkSource::Objective(id), &draft.body).await?;
    log::nudge_pg(&mut tx, world_id, by).await;
    let objective = load_pg(&mut tx, id).await?;
    tx.commit().await?;
    Ok(objective)
}

/// Deletes an objective. What it granted stays granted; its log stays, by
/// its title (spec edge case "A deleted objective").
pub async fn delete_pg(conn: &mut PgConnection, id: Uuid, by: Uuid) -> Outcome<bool> {
    let mut tx = conn.begin().await?;
    let Some(objective) = sqlx::query!(
        "SELECT world_id, title FROM world_objectives WHERE id = $1",
        id
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    log::record_pg(
        &mut tx,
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
    )
    .await?;
    sqlx::query!("DELETE FROM world_objectives WHERE id = $1", id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

/// Puts the listed objectives in that order; ones not listed keep their
/// places after them.
pub async fn reorder_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    by: Uuid,
    ids: &[Uuid],
) -> Outcome<()> {
    let mut tx = conn.begin().await?;
    let mut all: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM world_objectives WHERE world_id = $1 ORDER BY position, created_at",
        world_id
    )
    .fetch_all(&mut *tx)
    .await?;
    if ids.iter().any(|id| !all.contains(id)) {
        return Err("Objective not found".into());
    }
    all.retain(|id| !ids.contains(id));
    for (position, id) in ids.iter().chain(all.iter()).enumerate() {
        sqlx::query!(
            "UPDATE world_objectives SET position = $2 WHERE id = $1",
            id,
            position as i32
        )
        .execute(&mut *tx)
        .await?;
    }
    log::nudge_pg(&mut tx, world_id, by).await;
    tx.commit().await?;
    Ok(())
}

/// The world's objectives in the Game Master's order, narrowed by `filter`.
/// Visibility is the caller's: filter the result through the reader's sight.
pub async fn list_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    filter: &ListFilter,
) -> Result<Vec<Objective>, sqlx::Error> {
    let tag = filter
        .tag
        .as_ref()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty());
    let mut rows = sqlx::query_as!(
        Objective,
        r#"SELECT id, world_id, title, body, giver_actor_id, place_lore_entry_id, place_scene_id,
                  status, status_changed_at, status_changed_by,
                  tags AS "tags: Vec<Option<String>>", position, created_by, updated_by,
                  created_at, updated_at
           FROM world_objectives
           WHERE world_id = $1
             AND ($2::text IS NULL OR status = $2)
             AND ($3::text IS NULL OR tags @> ARRAY[$3::text])
           ORDER BY position, created_at"#,
        world_id,
        filter.status,
        tag,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(words) = filter.search.as_ref().map(|s| s.trim().to_lowercase())
        && !words.is_empty()
    {
        let ids: Vec<Uuid> = rows.iter().map(|o| o.id).collect();
        let task_text = sqlx::query!(
            "SELECT objective_id, title, body FROM world_objective_tasks
             WHERE objective_id = ANY($1) AND hidden = false",
            &ids,
        )
        .fetch_all(&mut *conn)
        .await?;
        rows.retain(|o| {
            o.title.to_lowercase().contains(&words)
                || o.body.to_lowercase().contains(&words)
                || task_text.iter().any(|t| {
                    t.objective_id == o.id
                        && (t.title.to_lowercase().contains(&words)
                            || t.body.to_lowercase().contains(&words))
                })
        });
    }
    Ok(rows)
}

/// Sub-tasks of these objectives, in order.
pub async fn tasks_of_pg(
    conn: &mut PgConnection,
    objective_ids: &[Uuid],
) -> Result<Vec<ObjectiveTask>, sqlx::Error> {
    sqlx::query_as!(
        ObjectiveTask,
        "SELECT id, objective_id, title, body, optional, hidden, status, status_changed_at,
                status_changed_by, position, created_by, updated_by, created_at, updated_at
         FROM world_objective_tasks WHERE objective_id = ANY($1)
         ORDER BY position, created_at",
        objective_ids,
    )
    .fetch_all(conn)
    .await
}

/// Adds a sub-task, last in its objective's order. Returns its id.
pub async fn add_task_pg(
    conn: &mut PgConnection,
    objective_id: Uuid,
    by: Uuid,
    draft: TaskDraft,
) -> Outcome<Uuid> {
    let mut tx = conn.begin().await?;
    let world_id = world_of_objective_pg(&mut tx, objective_id)
        .await?
        .ok_or("Objective not found")?;
    let title = draft.title.trim().to_string();
    if title.is_empty() {
        return Err("A sub-task needs a title".into());
    }
    let next = sqlx::query_scalar!(
        "SELECT MAX(position) FROM world_objective_tasks WHERE objective_id = $1",
        objective_id
    )
    .fetch_one(&mut *tx)
    .await?;
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_objective_tasks (id, objective_id, title, body, optional, hidden,
             position, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)",
        id,
        objective_id,
        title,
        draft.body,
        draft.optional,
        draft.hidden,
        next.map_or(0, |n| n + 1),
        by,
    )
    .execute(&mut *tx)
    .await?;
    store_links_pg(
        &mut tx,
        world_id,
        LinkSource::ObjectiveTask(id),
        &draft.body,
    )
    .await?;
    log::nudge_pg(&mut tx, world_id, by).await;
    tx.commit().await?;
    Ok(id)
}

/// Rewrites a sub-task. Returns its objective's id.
pub async fn update_task_pg(
    conn: &mut PgConnection,
    task_id: Uuid,
    by: Uuid,
    draft: TaskDraft,
) -> Outcome<Uuid> {
    let mut tx = conn.begin().await?;
    let (world_id, objective_id) = world_of_task_pg(&mut tx, task_id)
        .await?
        .ok_or("Sub-task not found")?;
    let title = draft.title.trim().to_string();
    if title.is_empty() {
        return Err("A sub-task needs a title".into());
    }
    sqlx::query!(
        "UPDATE world_objective_tasks SET title = $2, body = $3, optional = $4, hidden = $5,
             updated_by = $6, updated_at = $7
         WHERE id = $1",
        task_id,
        title,
        draft.body,
        draft.optional,
        draft.hidden,
        by,
        Utc::now(),
    )
    .execute(&mut *tx)
    .await?;
    store_links_pg(
        &mut tx,
        world_id,
        LinkSource::ObjectiveTask(task_id),
        &draft.body,
    )
    .await?;
    log::nudge_pg(&mut tx, world_id, by).await;
    tx.commit().await?;
    Ok(objective_id)
}

/// Deletes a sub-task. Returns its objective's id.
pub async fn delete_task_pg(conn: &mut PgConnection, task_id: Uuid, by: Uuid) -> Outcome<Uuid> {
    let mut tx = conn.begin().await?;
    let (world_id, objective_id) = world_of_task_pg(&mut tx, task_id)
        .await?
        .ok_or("Sub-task not found")?;
    sqlx::query!("DELETE FROM world_objective_tasks WHERE id = $1", task_id)
        .execute(&mut *tx)
        .await?;
    log::nudge_pg(&mut tx, world_id, by).await;
    tx.commit().await?;
    Ok(objective_id)
}

/// Puts the listed sub-tasks of an objective in that order.
pub async fn reorder_tasks_pg(
    conn: &mut PgConnection,
    objective_id: Uuid,
    by: Uuid,
    ids: &[Uuid],
) -> Outcome<()> {
    let mut tx = conn.begin().await?;
    let world_id = world_of_objective_pg(&mut tx, objective_id)
        .await?
        .ok_or("Objective not found")?;
    let mut all: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM world_objective_tasks WHERE objective_id = $1 ORDER BY position, created_at",
        objective_id
    )
    .fetch_all(&mut *tx)
    .await?;
    if ids.iter().any(|id| !all.contains(id)) {
        return Err("Sub-task not found".into());
    }
    all.retain(|id| !ids.contains(id));
    for (position, id) in ids.iter().chain(all.iter()).enumerate() {
        sqlx::query!(
            "UPDATE world_objective_tasks SET position = $2 WHERE id = $1",
            id,
            position as i32
        )
        .execute(&mut *tx)
        .await?;
    }
    log::nudge_pg(&mut tx, world_id, by).await;
    tx.commit().await?;
    Ok(())
}

/// Complete, fail or reopen an objective (FR-003, FR-014). Its sub-tasks
/// stay as they are (FR-015). Setting the status it already has changes
/// nothing and logs nothing.
pub async fn set_status_pg(
    conn: &mut PgConnection,
    id: Uuid,
    by: Uuid,
    status: &str,
) -> Outcome<Objective> {
    let mut tx = conn.begin().await?;
    let objective = sqlx::query_as!(
        Objective,
        r#"SELECT id, world_id, title, body, giver_actor_id, place_lore_entry_id, place_scene_id,
                  status, status_changed_at, status_changed_by,
                  tags AS "tags: Vec<Option<String>>", position, created_by, updated_by,
                  created_at, updated_at
           FROM world_objectives WHERE id = $1 FOR UPDATE"#,
        id
    )
    .fetch_optional(&mut *tx)
    .await?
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
    let now = Utc::now();
    sqlx::query!(
        "UPDATE world_objectives SET status = $2, status_changed_at = $3,
             status_changed_by = $4, updated_by = $4, updated_at = $3
         WHERE id = $1",
        id,
        status,
        now,
        by,
    )
    .execute(&mut *tx)
    .await?;
    log::record_pg(
        &mut tx,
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
    )
    .await?;
    let objective = load_pg(&mut tx, id).await?;
    tx.commit().await?;
    Ok(objective)
}

/// Clear, fail or reopen a sub-task (FR-003, FR-014). For a hidden
/// sub-task, `show` decides whether it is shown to everyone who sees its
/// objective; absent, it is shown when cleared and kept hidden when failed
/// (FR-016). Returns the objective's id.
pub async fn settle_task_pg(
    conn: &mut PgConnection,
    task_id: Uuid,
    by: Uuid,
    status: &str,
    show: Option<bool>,
) -> Outcome<Uuid> {
    let mut tx = conn.begin().await?;
    let task = sqlx::query!(
        "SELECT objective_id, hidden, status FROM world_objective_tasks WHERE id = $1 FOR UPDATE",
        task_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or("Sub-task not found")?;
    let world_id = world_of_objective_pg(&mut tx, task.objective_id)
        .await?
        .ok_or("Objective not found")?;
    let action = match status {
        CLEARED => Action::TaskCleared,
        FAILED => Action::TaskFailed,
        OPEN => Action::TaskReopened,
        _ => return Err("Unknown status".into()),
    };
    if task.hidden && status != OPEN && show.unwrap_or(status == CLEARED) {
        crate::graphql::reveals::reveal(
            &mut tx,
            world_id,
            by,
            RevealTarget::ObjectiveTask,
            task_id,
            &[],
        )
        .await?
        .map_err(|refusal| refusal.message())?;
    }
    if task.status == status {
        tx.commit().await?;
        return Ok(task.objective_id);
    }
    let now = Utc::now();
    sqlx::query!(
        "UPDATE world_objective_tasks SET status = $2, status_changed_at = $3,
             status_changed_by = $4, updated_by = $4, updated_at = $3
         WHERE id = $1",
        task_id,
        status,
        now,
        by,
    )
    .execute(&mut *tx)
    .await?;
    let (objective_title, task_title) =
        log::titles_pg(&mut tx, task.objective_id, Some(task_id)).await?;
    log::record_pg(
        &mut tx,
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
    )
    .await?;
    tx.commit().await?;
    Ok(task.objective_id)
}
