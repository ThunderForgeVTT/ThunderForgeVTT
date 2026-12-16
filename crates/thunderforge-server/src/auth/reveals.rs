//! What the Game Master has shown players (spec 105, US4).
//!
//! A reveal shows one NPC, one lore entry, one objective or one sub-task of
//! an objective (spec 106) either to **the party** (every
//! member of the world, including characters claimed later) or to **one
//! character**, for a secret. A player sees what was shown to the party, and
//! what was shown to a character they hold. Withdrawing a reveal deletes it.
//!
//! This module only answers "was it shown"; whether that is enough to see
//! the thing is decided by `npc_visibility` and `lore_visibility`, which also
//! weigh their own rules (an NPC's `visible_to_players`, an entry not being
//! hidden at all).

use std::collections::HashSet;

use uuid::Uuid;

/// The kinds of thing a Game Master may show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevealTarget {
    Actor,
    LoreEntry,
    /// Spec 106: an objective, hidden from players until shown.
    Objective,
    /// Spec 106: one sub-task, for a sub-task marked hidden.
    ObjectiveTask,
}

impl RevealTarget {
    pub fn as_db_str(self) -> &'static str {
        match self {
            RevealTarget::Actor => "actor",
            RevealTarget::LoreEntry => "lore_entry",
            RevealTarget::Objective => "objective",
            RevealTarget::ObjectiveTask => "objective_task",
        }
    }
}

/// Spec 108: the `target_kind` of a secret's reveal. Not a
/// [`RevealTarget`]: secrets have their own tools, and every reader of
/// whole-thing reveals leaves these rows out.
pub const LORE_SECRET: &str = "lore_secret";

/// Every target of this kind in `world_id` shown to the party or to one of
/// the characters in `held`.
pub async fn revealed_in_world_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    target: RevealTarget,
    held: &HashSet<Uuid>,
) -> Result<HashSet<Uuid>, sqlx::Error> {
    let held: Vec<Uuid> = held.iter().copied().collect();
    let rows = sqlx::query!(
        "SELECT target_actor_id, target_lore_entry_id, target_objective_id,
                target_objective_task_id
         FROM world_reveals
         WHERE world_id = $1 AND target_kind = $2
           AND (to_actor_id IS NULL OR to_actor_id = ANY($3))",
        world_id,
        target.as_db_str(),
        &held,
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| match target {
            RevealTarget::Actor => row.target_actor_id,
            RevealTarget::LoreEntry => row.target_lore_entry_id,
            RevealTarget::Objective => row.target_objective_id,
            RevealTarget::ObjectiveTask => row.target_objective_task_id,
        })
        .collect())
}

/// Spec 108 (FR-027): every `(entry, secret key)` in `world_id` shown to
/// the party or to a character in `held`.
pub async fn revealed_secrets_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    held: &HashSet<Uuid>,
) -> Result<HashSet<(Uuid, String)>, sqlx::Error> {
    let held: Vec<Uuid> = held.iter().copied().collect();
    Ok(sqlx::query!(
        "SELECT target_lore_entry_id, target_secret_key
         FROM world_reveals
         WHERE world_id = $1 AND target_kind = $2
           AND (to_actor_id IS NULL OR to_actor_id = ANY($3))",
        world_id,
        LORE_SECRET,
        &held,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter_map(|row| Some((row.target_lore_entry_id?, row.target_secret_key?)))
    .collect())
}

/// Whether this one target was shown to the party or to a character in `held`.
pub async fn is_revealed_pg(
    conn: &mut sqlx::PgConnection,
    target: RevealTarget,
    target_id: Uuid,
    held: &HashSet<Uuid>,
) -> Result<bool, sqlx::Error> {
    let held: Vec<Uuid> = held.iter().copied().collect();
    let found = match target {
        RevealTarget::Actor => {
            sqlx::query_scalar!(
                r#"SELECT EXISTS (
                 SELECT 1 FROM world_reveals
                 WHERE target_actor_id = $1
                   AND (to_actor_id IS NULL OR to_actor_id = ANY($2))
               ) AS "found!""#,
                target_id,
                &held,
            )
            .fetch_one(&mut *conn)
            .await?
        }
        RevealTarget::LoreEntry => {
            sqlx::query_scalar!(
                // Spec 108: a secret shown is not its entry shown.
                r#"SELECT EXISTS (
                 SELECT 1 FROM world_reveals
                 WHERE target_lore_entry_id = $1 AND target_kind = $2
                   AND (to_actor_id IS NULL OR to_actor_id = ANY($3))
               ) AS "found!""#,
                target_id,
                RevealTarget::LoreEntry.as_db_str(),
                &held,
            )
            .fetch_one(&mut *conn)
            .await?
        }
        RevealTarget::Objective => {
            sqlx::query_scalar!(
                r#"SELECT EXISTS (
                 SELECT 1 FROM world_reveals
                 WHERE target_objective_id = $1
                   AND (to_actor_id IS NULL OR to_actor_id = ANY($2))
               ) AS "found!""#,
                target_id,
                &held,
            )
            .fetch_one(&mut *conn)
            .await?
        }
        RevealTarget::ObjectiveTask => {
            sqlx::query_scalar!(
                r#"SELECT EXISTS (
                 SELECT 1 FROM world_reveals
                 WHERE target_objective_task_id = $1
                   AND (to_actor_id IS NULL OR to_actor_id = ANY($2))
               ) AS "found!""#,
                target_id,
                &held,
            )
            .fetch_one(&mut *conn)
            .await?
        }
    };
    Ok(found)
}
