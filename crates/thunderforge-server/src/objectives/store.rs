//! Writing, organising and settling objectives (spec 106 US1, US3).
//!
//! Plain functions over a connection, each one transaction, so the domain
//! rules are tested without GraphQL. Who may call them is the caller's
//! question: every function here assumes the caller runs the world.

use uuid::Uuid;

use crate::auth::reveals::RevealTarget;

/// A refusal in words for the Game Master, or a database failure.
#[derive(Debug)]
pub struct Refusal(pub String);

/// A database failure, in the words the Game Master is given.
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

/// The functions, through sqlx.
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
pub async fn world_of_objective_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("SELECT world_id FROM world_objectives WHERE id = $1", id)
        .fetch_optional(conn)
        .await
}

/// The world and objective a sub-task is in.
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

/// For a reveal: the objective an objective or sub-task target belongs to,
/// if it is in `world_id`.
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

/// Narrowing a list (FR-004).
#[derive(Debug, Clone, Default)]
pub struct ListFilter {
    pub status: Option<String>,
    pub tag: Option<String>,
    pub search: Option<String>,
}
