//! What of a world's objectives one reader may see (spec 106, research R2).
//!
//! # The rule
//!
//! - Whoever runs the world sees every objective and every sub-task.
//! - A player sees an objective once it is revealed to the party, or to a
//!   character they hold. There is no other way: every objective starts
//!   hidden (FR-007).
//! - A player sees a sub-task of an objective they see, unless the sub-task
//!   is marked hidden. A hidden sub-task needs a reveal of its own, to the
//!   party or to a character they hold, and its objective seen too (FR-009).
//!
//! One [`ObjectiveSight`] is built per read and asked about every objective
//! and sub-task the read touches: lists, single reads, the log, links and
//! backlinks. There is no second path to get wrong (FR-010).

use std::collections::HashSet;

use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::schema::{world_objective_tasks, world_objectives, world_reveals};

#[derive(Debug, Clone, Default)]
pub struct ObjectiveSight {
    runs_world: bool,
    /// Objectives shown to the party or to a held character.
    objectives: HashSet<Uuid>,
    /// Those shown only to held characters, not to the party.
    secret_objectives: HashSet<Uuid>,
    /// Sub-tasks shown on their own.
    tasks: HashSet<Uuid>,
    secret_tasks: HashSet<Uuid>,
}

impl ObjectiveSight {
    /// Someone who runs the world.
    pub fn game_master() -> Self {
        ObjectiveSight {
            runs_world: true,
            ..Default::default()
        }
    }

    /// `viewer`'s sight of `world_id`'s objectives.
    pub fn for_viewer(
        conn: &mut PgConnection,
        viewer: Viewer,
        world_id: Uuid,
    ) -> QueryResult<Self> {
        if viewer.runs_world(conn, world_id) {
            return Ok(Self::game_master());
        }
        let held = crate::auth::npc_visibility::held_in_world(conn, viewer.user_id, world_id)?;
        Self::for_held(conn, world_id, &held)
    }

    /// [`ObjectiveSight::for_viewer`] through sqlx (spec 109).
    pub async fn for_viewer_pg(
        conn: &mut sqlx::PgConnection,
        viewer: Viewer,
        world_id: Uuid,
    ) -> Result<Self, sqlx::Error> {
        if viewer.runs_world_pg(conn, world_id).await {
            return Ok(Self::game_master());
        }
        let held =
            crate::auth::npc_visibility::held_in_world_pg(conn, viewer.user_id, world_id).await?;
        Self::for_held_pg(conn, world_id, &held).await
    }

    /// The sight of a player holding `held` in `world_id`.
    pub fn for_held(
        conn: &mut PgConnection,
        world_id: Uuid,
        held: &HashSet<Uuid>,
    ) -> QueryResult<Self> {
        let held: Vec<Uuid> = held.iter().copied().collect();
        let rows = world_reveals::table
            .filter(world_reveals::world_id.eq(world_id))
            .filter(world_reveals::target_kind.eq_any(["objective", "objective_task"]))
            .filter(
                world_reveals::to_actor_id
                    .is_null()
                    .or(world_reveals::to_actor_id.eq_any(held)),
            )
            .select((
                world_reveals::target_objective_id,
                world_reveals::target_objective_task_id,
                world_reveals::to_actor_id,
            ))
            .load::<(Option<Uuid>, Option<Uuid>, Option<Uuid>)>(conn)?;
        Ok(Self::from_reveals(rows))
    }

    /// [`ObjectiveSight::for_held`] through sqlx (spec 109).
    pub async fn for_held_pg(
        conn: &mut sqlx::PgConnection,
        world_id: Uuid,
        held: &HashSet<Uuid>,
    ) -> Result<Self, sqlx::Error> {
        let held: Vec<Uuid> = held.iter().copied().collect();
        let rows = sqlx::query!(
            "SELECT target_objective_id, target_objective_task_id, to_actor_id
             FROM world_reveals
             WHERE world_id = $1
               AND target_kind IN ('objective', 'objective_task')
               AND (to_actor_id IS NULL OR to_actor_id = ANY($2))",
            world_id,
            &held,
        )
        .fetch_all(conn)
        .await?
        .into_iter()
        .map(|row| {
            (
                row.target_objective_id,
                row.target_objective_task_id,
                row.to_actor_id,
            )
        })
        .collect();
        Ok(Self::from_reveals(rows))
    }

    /// The sight the reveal rows `(objective, task, to)` give.
    fn from_reveals(rows: Vec<(Option<Uuid>, Option<Uuid>, Option<Uuid>)>) -> Self {
        let mut sight = ObjectiveSight::default();
        let mut party_objectives = HashSet::new();
        let mut party_tasks = HashSet::new();
        for (objective, task, to) in rows {
            if let Some(id) = objective {
                sight.objectives.insert(id);
                if to.is_none() {
                    party_objectives.insert(id);
                }
            }
            if let Some(id) = task {
                sight.tasks.insert(id);
                if to.is_none() {
                    party_tasks.insert(id);
                }
            }
        }
        sight.secret_objectives = sight
            .objectives
            .difference(&party_objectives)
            .copied()
            .collect();
        sight.secret_tasks = sight.tasks.difference(&party_tasks).copied().collect();
        sight
    }

    pub fn runs_world(&self) -> bool {
        self.runs_world
    }

    pub fn sees_objective(&self, objective_id: Uuid) -> bool {
        self.runs_world || self.objectives.contains(&objective_id)
    }

    pub fn sees_task(&self, objective_id: Uuid, task_id: Uuid, hidden: bool) -> bool {
        self.runs_world
            || (self.sees_objective(objective_id) && (!hidden || self.tasks.contains(&task_id)))
    }

    /// Shown to the reader's character alone, not to the party.
    pub fn secret_objective(&self, objective_id: Uuid) -> bool {
        !self.runs_world && self.secret_objectives.contains(&objective_id)
    }

    pub fn secret_task(&self, task_id: Uuid) -> bool {
        !self.runs_world && self.secret_tasks.contains(&task_id)
    }

    /// The ids of the objectives this reader may see in `world_id`.
    pub fn visible_objective_ids(
        &self,
        conn: &mut PgConnection,
        world_id: Uuid,
    ) -> QueryResult<Vec<Uuid>> {
        let all: Vec<Uuid> = world_objectives::table
            .filter(world_objectives::world_id.eq(world_id))
            .select(world_objectives::id)
            .load(conn)?;
        Ok(all
            .into_iter()
            .filter(|id| self.sees_objective(*id))
            .collect())
    }

    /// [`ObjectiveSight::visible_objective_ids`] through sqlx (spec 109).
    pub async fn visible_objective_ids_pg(
        &self,
        conn: &mut sqlx::PgConnection,
        world_id: Uuid,
    ) -> Result<Vec<Uuid>, sqlx::Error> {
        let all = sqlx::query_scalar!(
            "SELECT id FROM world_objectives WHERE world_id = $1",
            world_id
        )
        .fetch_all(conn)
        .await?;
        Ok(all
            .into_iter()
            .filter(|id| self.sees_objective(*id))
            .collect())
    }

    /// Whether this reader may see the sub-task `task_id`, looked up.
    pub fn sees_task_by_id(&self, conn: &mut PgConnection, task_id: Uuid) -> QueryResult<bool> {
        let row = world_objective_tasks::table
            .find(task_id)
            .select((
                world_objective_tasks::objective_id,
                world_objective_tasks::hidden,
            ))
            .first::<(Uuid, bool)>(conn)
            .optional()?;
        Ok(row.is_some_and(|(objective, hidden)| self.sees_task(objective, task_id, hidden)))
    }

    /// [`ObjectiveSight::sees_task_by_id`] through sqlx (spec 109).
    pub async fn sees_task_by_id_pg(
        &self,
        conn: &mut sqlx::PgConnection,
        task_id: Uuid,
    ) -> Result<bool, sqlx::Error> {
        let row = sqlx::query!(
            "SELECT objective_id, hidden FROM world_objective_tasks WHERE id = $1 LIMIT 1",
            task_id,
        )
        .fetch_optional(conn)
        .await?;
        Ok(row.is_some_and(|row| self.sees_task(row.objective_id, task_id, row.hidden)))
    }
}

#[cfg(test)]
#[path = "objective_visibility_tests.rs"]
mod tests;
