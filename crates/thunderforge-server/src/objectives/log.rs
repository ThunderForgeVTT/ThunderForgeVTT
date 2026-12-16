//! The activity log of objectives (spec 106 US5, FR-026 to FR-030).
//!
//! Every step of an objective's life is one row of `world_objective_log`,
//! written in the same transaction as the step, and one `world_events` row
//! (code 44) recorded with it. The event is the audit record AGENTS.md asks
//! for and the nudge that tells clients to refetch; it carries no ids
//! (research R4). The log row holds what the event cannot: the titles as
//! they were, the characters involved, the words of a grant.
//!
//! Nothing updates or deletes a log row. A correction is a new step.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::objective_visibility::ObjectiveSight;
use crate::auth::reveals::RevealTarget;
use crate::objectives::models::LogRow;
use crate::schema::{world_objective_log, world_objective_tasks, world_objectives};
use crate::world_events::{EVENT_CODE_OBJECTIVES_CHANGED, record_world_event};

/// One kind of step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Written,
    Shown,
    Withdrawn,
    TaskCleared,
    TaskFailed,
    TaskReopened,
    Completed,
    Failed,
    Reopened,
    Granted,
    Revoked,
    Deleted,
}

impl Action {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Action::Written => "written",
            Action::Shown => "shown",
            Action::Withdrawn => "withdrawn",
            Action::TaskCleared => "task_cleared",
            Action::TaskFailed => "task_failed",
            Action::TaskReopened => "task_reopened",
            Action::Completed => "completed",
            Action::Failed => "failed",
            Action::Reopened => "reopened",
            Action::Granted => "granted",
            Action::Revoked => "revoked",
            Action::Deleted => "deleted",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "written" => Action::Written,
            "shown" => Action::Shown,
            "withdrawn" => Action::Withdrawn,
            "task_cleared" => Action::TaskCleared,
            "task_failed" => Action::TaskFailed,
            "task_reopened" => Action::TaskReopened,
            "completed" => Action::Completed,
            "failed" => Action::Failed,
            "reopened" => Action::Reopened,
            "granted" => Action::Granted,
            "revoked" => Action::Revoked,
            "deleted" => Action::Deleted,
            _ => return None,
        })
    }

    /// Steps only whoever runs the world reads: writing is before anything
    /// is shown, and a withdrawal is about something the player no longer
    /// sees.
    pub fn game_master_only(self) -> bool {
        matches!(self, Action::Written | Action::Withdrawn | Action::Deleted)
    }
}

/// One step to record.
pub struct Step {
    pub world_id: Uuid,
    pub by: Uuid,
    pub action: Action,
    pub objective_id: Option<Uuid>,
    pub task_id: Option<Uuid>,
    pub objective_title: String,
    pub task_title: Option<String>,
    pub detail: Option<String>,
    pub actor_ids: Vec<Uuid>,
    pub to_party: bool,
    pub grant_id: Option<Uuid>,
}

/// The nudge alone, for a change that is not a step (an edit of the text,
/// a new order). Returns the event's id when it was recorded.
pub fn nudge(conn: &mut PgConnection, world_id: Uuid, by: Uuid) -> Option<i64> {
    record_world_event(
        conn,
        world_id,
        EVENT_CODE_OBJECTIVES_CHANGED,
        Some(serde_json::json!({ "action": "changed" })),
        by,
    )
    .ok()
}

/// Records `step` and its world event.
pub fn record(conn: &mut PgConnection, step: Step) -> QueryResult<Uuid> {
    let event_id = nudge(conn, step.world_id, step.by);
    let id = Uuid::now_v7();
    let actors: Vec<Option<Uuid>> = step.actor_ids.into_iter().map(Some).collect();
    diesel::insert_into(world_objective_log::table)
        .values((
            world_objective_log::id.eq(id),
            world_objective_log::world_id.eq(step.world_id),
            world_objective_log::world_event_id.eq(event_id),
            world_objective_log::action.eq(step.action.as_db_str()),
            world_objective_log::objective_id.eq(step.objective_id),
            world_objective_log::task_id.eq(step.task_id),
            world_objective_log::objective_title.eq(step.objective_title),
            world_objective_log::task_title.eq(step.task_title),
            world_objective_log::detail.eq(step.detail),
            world_objective_log::actor_ids.eq(actors),
            world_objective_log::to_party.eq(step.to_party),
            world_objective_log::grant_id.eq(step.grant_id),
            world_objective_log::created_by.eq(step.by),
        ))
        .execute(conn)?;
    Ok(id)
}

/// [`nudge`] through sqlx (spec 109).
pub async fn nudge_pg(conn: &mut sqlx::PgConnection, world_id: Uuid, by: Uuid) -> Option<i64> {
    crate::world_events::record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_OBJECTIVES_CHANGED,
        Some(serde_json::json!({ "action": "changed" })),
        by,
    )
    .await
    .ok()
}

/// [`record`] through sqlx (spec 109): the step and its world event.
pub async fn record_pg(conn: &mut sqlx::PgConnection, step: Step) -> Result<Uuid, sqlx::Error> {
    let event_id = nudge_pg(&mut *conn, step.world_id, step.by).await;
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_objective_log (id, world_id, world_event_id, action, objective_id,
             task_id, objective_title, task_title, detail, actor_ids, to_party, grant_id,
             created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        id,
        step.world_id,
        event_id,
        step.action.as_db_str(),
        step.objective_id,
        step.task_id,
        step.objective_title,
        step.task_title,
        step.detail,
        &step.actor_ids[..],
        step.to_party,
        step.grant_id,
        step.by,
    )
    .execute(&mut *conn)
    .await?;
    Ok(id)
}

/// [`titles`] through sqlx (spec 109).
pub async fn titles_pg(
    conn: &mut sqlx::PgConnection,
    objective_id: Uuid,
    task_id: Option<Uuid>,
) -> Result<(String, Option<String>), sqlx::Error> {
    let objective = sqlx::query_scalar!(
        "SELECT title FROM world_objectives WHERE id = $1",
        objective_id
    )
    .fetch_one(&mut *conn)
    .await?;
    let task = match task_id {
        Some(id) => Some(
            sqlx::query_scalar!("SELECT title FROM world_objective_tasks WHERE id = $1", id)
                .fetch_one(&mut *conn)
                .await?,
        ),
        None => None,
    };
    Ok((objective, task))
}

/// [`record_reveal`] through sqlx (spec 109).
pub async fn record_reveal_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    by: Uuid,
    target: RevealTarget,
    target_id: Uuid,
    to: &[Option<Uuid>],
    action: Action,
) -> Result<(), sqlx::Error> {
    let (objective_id, task_id) = match target {
        RevealTarget::Objective => (target_id, None),
        RevealTarget::ObjectiveTask => (
            sqlx::query_scalar!(
                "SELECT objective_id FROM world_objective_tasks WHERE id = $1",
                target_id
            )
            .fetch_one(&mut *conn)
            .await?,
            Some(target_id),
        ),
        _ => return Ok(()),
    };
    let (objective_title, task_title) = titles_pg(&mut *conn, objective_id, task_id).await?;
    let to_party = to.iter().any(Option::is_none);
    record_pg(
        conn,
        Step {
            world_id,
            by,
            action,
            objective_id: Some(objective_id),
            task_id,
            objective_title,
            task_title,
            detail: None,
            actor_ids: to.iter().flatten().copied().collect(),
            to_party,
            grant_id: None,
        },
    )
    .await?;
    Ok(())
}

/// The titles a step about `objective_id` (and `task_id`) snapshots.
pub fn titles(
    conn: &mut PgConnection,
    objective_id: Uuid,
    task_id: Option<Uuid>,
) -> QueryResult<(String, Option<String>)> {
    let objective = world_objectives::table
        .find(objective_id)
        .select(world_objectives::title)
        .first::<String>(conn)?;
    let task = match task_id {
        Some(id) => Some(
            world_objective_tasks::table
                .find(id)
                .select(world_objective_tasks::title)
                .first::<String>(conn)?,
        ),
        None => None,
    };
    Ok((objective, task))
}

/// Logs a reveal or a withdrawal of an objective or a sub-task. `to` holds
/// one entry per recipient, `None` for the party.
pub fn record_reveal(
    conn: &mut PgConnection,
    world_id: Uuid,
    by: Uuid,
    target: RevealTarget,
    target_id: Uuid,
    to: &[Option<Uuid>],
    action: Action,
) -> QueryResult<()> {
    let (objective_id, task_id) = match target {
        RevealTarget::Objective => (target_id, None),
        RevealTarget::ObjectiveTask => (
            world_objective_tasks::table
                .find(target_id)
                .select(world_objective_tasks::objective_id)
                .first::<Uuid>(conn)?,
            Some(target_id),
        ),
        _ => return Ok(()),
    };
    let (objective_title, task_title) = titles(conn, objective_id, task_id)?;
    let to_party = to.iter().any(Option::is_none);
    record(
        conn,
        Step {
            world_id,
            by,
            action,
            objective_id: Some(objective_id),
            task_id,
            objective_title,
            task_title,
            detail: None,
            actor_ids: to.iter().flatten().copied().collect(),
            to_party,
            grant_id: None,
        },
    )?;
    Ok(())
}

/// Which log rows one reader is given.
pub struct LogFilter {
    pub objective_id: Option<Uuid>,
    pub actor_id: Option<Uuid>,
    pub before: Option<DateTime<Utc>>,
    pub after: Option<DateTime<Utc>>,
    pub limit: i64,
}

/// One row as a reader may read it: the titles and characters they may see.
#[derive(Debug, Clone)]
pub struct ReadRow {
    pub row: LogRow,
    pub objective_visible: bool,
    pub task_visible: bool,
    pub actor_ids: Vec<Uuid>,
}

/// Whether a reader with `sight`, holding `held`, may read `row` at all,
/// and how much of it (research R5).
pub fn read_row(
    row: LogRow,
    sight: &ObjectiveSight,
    held: &HashSet<Uuid>,
    task_hidden: &dyn Fn(Uuid) -> Option<bool>,
) -> Option<ReadRow> {
    let action = Action::from_db(&row.action)?;
    let actors = row.actors();
    if sight.runs_world() {
        return Some(ReadRow {
            objective_visible: true,
            task_visible: true,
            actor_ids: actors,
            row,
        });
    }
    if action.game_master_only() {
        return None;
    }
    let objective_visible = row.objective_id.is_some_and(|id| sight.sees_objective(id));
    let task_visible = match (row.objective_id, row.task_id) {
        (Some(objective), Some(task)) => {
            task_hidden(task).is_some_and(|hidden| sight.sees_task(objective, task, hidden))
        }
        _ => false,
    };
    let mine: Vec<Uuid> = actors
        .iter()
        .filter(|a| held.contains(a))
        .copied()
        .collect();
    let readable = match action {
        // A grant or revocation reaches its recipients even when the
        // objective does not (US6 scenario 4), and whoever sees the objective.
        Action::Granted | Action::Revoked => objective_visible || !mine.is_empty(),
        // A step about a sub-task needs the sub-task.
        Action::TaskCleared | Action::TaskFailed | Action::TaskReopened => task_visible,
        // A reveal of a sub-task: also the sub-task.
        Action::Shown if row.task_id.is_some() => task_visible,
        _ => objective_visible,
    };
    if !readable {
        return None;
    }
    // A player reads only their own characters' names on a row: who else
    // was shown a secret is the secret.
    Some(ReadRow {
        objective_visible,
        task_visible,
        actor_ids: mine,
        row,
    })
}

/// The log for `world_id` in `sight`'s view, newest first.
pub fn read_log(
    conn: &mut PgConnection,
    world_id: Uuid,
    sight: &ObjectiveSight,
    held: &HashSet<Uuid>,
    filter: &LogFilter,
) -> QueryResult<(Vec<ReadRow>, Option<DateTime<Utc>>)> {
    let limit = filter.limit.clamp(1, 100);
    let mut out = Vec::new();
    let mut before = filter.before;
    let mut next = None;
    // Rows a reader may not read are skipped, so a page is filled by reading
    // on. Bounded: at most ten batches.
    for _ in 0..10 {
        let mut query = world_objective_log::table
            .filter(world_objective_log::world_id.eq(world_id))
            .select(LogRow::as_select())
            .order(world_objective_log::created_at.desc())
            .limit(limit * 2)
            .into_boxed();
        if let Some(objective) = filter.objective_id {
            query = query.filter(world_objective_log::objective_id.eq(objective));
        }
        if let Some(actor) = filter.actor_id {
            query = query.filter(
                world_objective_log::actor_ids
                    .contains(vec![Some(actor)])
                    .or(world_objective_log::objective_id.eq_any(
                        crate::objectives::store::objectives_shown_to_actor(conn, world_id, actor)?,
                    )),
            );
        }
        if let Some(b) = before {
            query = query.filter(world_objective_log::created_at.lt(b));
        }
        if let Some(a) = filter.after {
            query = query.filter(world_objective_log::created_at.gt(a));
        }
        let rows: Vec<LogRow> = query.load(conn)?;
        let batch_len = rows.len() as i64;
        let task_ids: Vec<Uuid> = rows.iter().filter_map(|r| r.task_id).collect();
        let hidden: std::collections::HashMap<Uuid, bool> = world_objective_tasks::table
            .filter(world_objective_tasks::id.eq_any(task_ids))
            .select((world_objective_tasks::id, world_objective_tasks::hidden))
            .load::<(Uuid, bool)>(conn)?
            .into_iter()
            .collect();
        let lookup = |id: Uuid| hidden.get(&id).copied();
        for row in rows {
            let at = row.created_at;
            before = Some(at);
            if let Some(read) = read_row(row, sight, held, &lookup) {
                out.push(read);
                if out.len() as i64 == limit {
                    next = Some(at);
                    return Ok((out, next));
                }
            }
        }
        if batch_len < limit * 2 {
            return Ok((out, next));
        }
    }
    next = before;
    Ok((out, next))
}

/// [`read_log`] through sqlx (spec 109). The optional filters are
/// `IS NULL OR` parameters of one query rather than a query built per
/// filter.
pub async fn read_log_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    sight: &ObjectiveSight,
    held: &HashSet<Uuid>,
    filter: &LogFilter,
) -> Result<(Vec<ReadRow>, Option<DateTime<Utc>>), sqlx::Error> {
    let limit = filter.limit.clamp(1, 100);
    let mut out = Vec::new();
    let mut before = filter.before;
    let mut next = None;
    for _ in 0..10 {
        let shown: Vec<Uuid> = match filter.actor_id {
            Some(actor) => {
                crate::objectives::store::objectives_shown_to_actor_pg(&mut *conn, world_id, actor)
                    .await?
            }
            None => Vec::new(),
        };
        let rows: Vec<LogRow> = sqlx::query_as!(
            LogRow,
            r#"SELECT id, world_id, world_event_id, action, objective_id, task_id,
                      objective_title, task_title, detail,
                      actor_ids AS "actor_ids: Vec<Option<Uuid>>", to_party, created_by,
                      created_at, grant_id
               FROM world_objective_log
               WHERE world_id = $1
                 AND ($2::uuid IS NULL OR objective_id = $2)
                 AND ($3::uuid IS NULL OR actor_ids @> ARRAY[$3::uuid] OR objective_id = ANY($4))
                 AND ($5::timestamptz IS NULL OR created_at < $5)
                 AND ($6::timestamptz IS NULL OR created_at > $6)
               ORDER BY created_at DESC
               LIMIT $7"#,
            world_id,
            filter.objective_id,
            filter.actor_id,
            &shown,
            before,
            filter.after,
            limit * 2,
        )
        .fetch_all(&mut *conn)
        .await?;
        let batch_len = rows.len() as i64;
        let task_ids: Vec<Uuid> = rows.iter().filter_map(|r| r.task_id).collect();
        let hidden: std::collections::HashMap<Uuid, bool> = sqlx::query!(
            "SELECT id, hidden FROM world_objective_tasks WHERE id = ANY($1)",
            &task_ids,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|r| (r.id, r.hidden))
        .collect();
        let lookup = |id: Uuid| hidden.get(&id).copied();
        for row in rows {
            let at = row.created_at;
            before = Some(at);
            if let Some(read) = read_row(row, sight, held, &lookup) {
                out.push(read);
                if out.len() as i64 == limit {
                    next = Some(at);
                    return Ok((out, next));
                }
            }
        }
        if batch_len < limit * 2 {
            return Ok((out, next));
        }
    }
    next = before;
    Ok((out, next))
}
