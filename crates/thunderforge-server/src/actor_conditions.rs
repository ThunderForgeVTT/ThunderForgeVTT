//! The conditions a character is under (spec 067 Story 4).
//!
//! # The shape
//!
//! The *system* says which conditions exist and what the board draws for
//! each: its manifest's `conditions` block, read by
//! `thunderforge_pack_system_spec::conditions`. The *actor* holds the ones it is under:
//! rows in `world_actor_conditions`. This module joins the two, and it is the
//! only code that touches the table.
//!
//! A condition lives on the actor, not the token. It follows the character
//! from scene to scene and is drawn on every token of theirs; a token with no
//! actor carries none.
//!
//! # The invariant everything here rests on
//!
//! **A condition that is not declared does not exist.** A stored id the
//! manifest of the world's system does not declare is never handed to a
//! client, and it is not deleted either: a world that changes system and
//! changes back finds its characters as they were left. This is
//! `world_system_settings`' rule, for the same reason.
//!
//! # Who is told
//!
//! Nothing here decides that. Conditions ride on the token a viewer is sent
//! (`graphql::token_art`), so they reach exactly the clients that token
//! reaches. A change is announced with ids only, and each client reads again.

use std::collections::HashMap;

use uuid::Uuid;

use thunderforge_pack_system_spec::conditions::{SystemCondition, conditions_from_manifest};
use thunderforge_rules::conditions::{
    ConditionRules, EffectiveConditions, HeldRow,
    conditions_from_manifest as rules_conditions_from_manifest, effective,
};

use crate::world_events::{EVENT_CODE_ACTOR_SHEET_CHANGED, EVENT_CODE_TOKEN_CHANGED};
use crate::world_system_settings::manifest_of_system;

/// The conditions a system declares, in the order it declares them. A system
/// with no manifest, or no `conditions` block, declares none.
pub fn declarations_for_system(systems_dir: &str, system_id: &str) -> Vec<SystemCondition> {
    manifest_of_system(systems_dir, system_id)
        .map(|manifest| conditions_from_manifest(&manifest))
        .unwrap_or_default()
}

/// One condition an actor is under (spec 126 R4): who holds it, at what
/// level, and which held conditions imply it.
#[derive(Debug, Clone, PartialEq)]
pub struct HeldCondition {
    pub condition: SystemCondition,
    /// `manual` or an active effect's id, in the order applied; empty when
    /// it holds only by implication.
    pub sources: Vec<String>,
    /// For a levelled condition, its level.
    pub level: Option<u8>,
    /// The held conditions that imply it.
    pub implied: Vec<String>,
}

/// Each actor's stored rows and its world's system. One query.
async fn rows_by_actors_pg(
    conn: &mut sqlx::PgConnection,
    actor_ids: &[Uuid],
) -> Result<HashMap<Uuid, (String, Vec<HeldRow>)>, sqlx::Error> {
    if actor_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query!(
        "SELECT c.actor_id, c.condition_id, c.source_key, c.level, w.game_system_id
         FROM world_actor_conditions c
         JOIN world_actors a ON a.id = c.actor_id
         JOIN worlds w ON w.id = a.world_id
         WHERE c.actor_id = ANY($1)
         ORDER BY c.created_at, c.source_key",
        actor_ids
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut stored: HashMap<Uuid, (String, Vec<HeldRow>)> = HashMap::new();
    for row in rows {
        let Some(system_id) = row.game_system_id else {
            continue;
        };
        stored
            .entry(row.actor_id)
            .or_insert_with(|| (system_id, Vec::new()))
            .1
            .push(HeldRow {
                condition_id: row.condition_id,
                source_key: row.source_key,
                level: row.level.and_then(|l| u8::try_from(l).ok()),
            });
    }
    Ok(stored)
}

/// The conditions in force on each actor, as the rules read them (R4):
/// implied ones derived, levels capped, undeclared rows inert. An actor
/// under none is absent.
pub async fn effective_by_actors_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    actor_ids: &[Uuid],
) -> Result<HashMap<Uuid, EffectiveConditions>, sqlx::Error> {
    let stored = rows_by_actors_pg(conn, actor_ids).await?;
    let mut rules: HashMap<String, Vec<ConditionRules>> = HashMap::new();
    let mut out = HashMap::new();
    for (actor_id, (system_id, rows)) in stored {
        let declared = rules.entry(system_id).or_insert_with_key(|system_id| {
            manifest_of_system(systems_dir, system_id)
                .map(|manifest| rules_conditions_from_manifest(&manifest))
                .unwrap_or_default()
        });
        let in_force = effective(&rows, declared);
        if !in_force.held.is_empty() {
            out.insert(actor_id, in_force);
        }
    }
    Ok(out)
}

/// The declared conditions each of these actors is under, in manifest order,
/// implied ones included. An actor under none is absent. One query for any
/// number of actors, and no manifest is read unless one of them holds
/// something.
pub async fn held_by_actors_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    actor_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<HeldCondition>>, sqlx::Error> {
    let stored = rows_by_actors_pg(conn, actor_ids).await?;
    let mut declared: HashMap<String, (Vec<SystemCondition>, Vec<ConditionRules>)> = HashMap::new();
    let mut held = HashMap::new();
    for (actor_id, (system_id, rows)) in stored {
        let (declarations, rules) = declared.entry(system_id).or_insert_with_key(|system_id| {
            let manifest = manifest_of_system(systems_dir, system_id);
            (
                manifest
                    .as_ref()
                    .map(conditions_from_manifest)
                    .unwrap_or_default(),
                manifest
                    .as_ref()
                    .map(rules_conditions_from_manifest)
                    .unwrap_or_default(),
            )
        });
        let in_force = effective(&rows, rules);
        let conditions: Vec<HeldCondition> = declarations
            .iter()
            .filter_map(|declaration| {
                let state = in_force.held.get(&declaration.id)?;
                Some(HeldCondition {
                    condition: declaration.clone(),
                    sources: state.sources.clone(),
                    level: state.level,
                    implied: state.implied_by.clone(),
                })
            })
            .collect();
        if !conditions.is_empty() {
            held.insert(actor_id, conditions);
        }
    }
    Ok(held)
}

/// The declared conditions one actor is under, in manifest order.
pub async fn held_by_actor_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    actor_id: Uuid,
) -> Result<Vec<HeldCondition>, sqlx::Error> {
    Ok(held_by_actors_pg(conn, systems_dir, &[actor_id])
        .await?
        .remove(&actor_id)
        .unwrap_or_default())
}

/// Put an actor under a condition, as the `manual` source. Applying one it is
/// already under changes nothing, unless the condition is levelled: then
/// `level` sets the level, and no level raises it by one, capped at the
/// declared maximum (R4). The caller has checked that the condition is
/// declared.
pub async fn apply_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    actor_id: Uuid,
    condition_id: &str,
    applied_by: Uuid,
    level: Option<u8>,
) -> Result<(), sqlx::Error> {
    apply_from_pg(
        conn,
        systems_dir,
        actor_id,
        condition_id,
        applied_by,
        level,
        "manual",
    )
    .await
}

/// [`apply_pg`] for any source: `manual`, or the id of the active effect
/// that holds it (spec 126 R9), so the effect's ending lifts it.
pub async fn apply_from_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    actor_id: Uuid,
    condition_id: &str,
    applied_by: Uuid,
    level: Option<u8>,
    source_key: &str,
) -> Result<(), sqlx::Error> {
    let max = levels_of(conn, systems_dir, actor_id, condition_id)
        .await?
        .map(|levels| i16::from(levels.max.max(1)));
    // A levelled condition applied again goes up one; a level given sets it.
    // Either way within 1..=max. An unlevelled condition stores no level.
    let level = max.map(|max| level.map(|l| i16::from(l).clamp(1, max)));
    sqlx::query!(
        "INSERT INTO world_actor_conditions (actor_id, condition_id, applied_by, source_key, level)
         VALUES ($1, $2, $3, $6, CASE WHEN $5::smallint IS NULL THEN NULL
                                            ELSE COALESCE($4::smallint, 1) END)
         ON CONFLICT (actor_id, condition_id, source_key) DO UPDATE
         SET level = CASE WHEN $5::smallint IS NULL THEN NULL
                          ELSE COALESCE($4::smallint, LEAST(COALESCE(world_actor_conditions.level, 0) + 1, $5)) END",
        actor_id,
        condition_id,
        applied_by,
        level.flatten(),
        max,
        source_key,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The declared levels of a condition in the actor's world's system.
async fn levels_of(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    actor_id: Uuid,
    condition_id: &str,
) -> Result<Option<thunderforge_rules::manifest::ConditionLevels>, sqlx::Error> {
    let system_id = sqlx::query_scalar!(
        "SELECT w.game_system_id FROM world_actors a JOIN worlds w ON w.id = a.world_id
         WHERE a.id = $1",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten();
    Ok(system_id
        .and_then(|system_id| manifest_of_system(systems_dir, &system_id))
        .map(|manifest| rules_conditions_from_manifest(&manifest))
        .and_then(|declared| {
            declared
                .into_iter()
                .find(|c| c.id == condition_id)
                .and_then(|c| c.levels)
        }))
}

/// Lift the Game Master's own hold on a condition (the `manual` source).
/// What an active effect holds stays until the effect ends (spec 126).
/// Clearing one it is not under changes nothing — and an id nothing declares
/// may be cleared, which is how a row left behind by an older manifest is
/// removed.
pub async fn clear_pg(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
    condition_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM world_actor_conditions
         WHERE actor_id = $1 AND condition_id = $2 AND source_key = 'manual'",
        actor_id,
        condition_id,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Tell every seat to read this actor's conditions again: the sheet
/// (actor-sheet-changed) and the board (token-changed, once per scene one of
/// its tokens stands on). Ids only, never a condition — what a client may
/// know is decided by the read it makes next. Best-effort: a lost
/// announcement costs a client one read.
pub async fn announce_changed_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    actor_id: Uuid,
    user_id: Uuid,
) {
    use crate::world_events::record_world_event_pg;

    let _ = record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_ACTOR_SHEET_CHANGED,
        Some(serde_json::json!({
            "action": "changed",
            "actorId": actor_id,
            "dataType": "conditions",
        })),
        user_id,
    )
    .await;

    let placed = sqlx::query!(
        "SELECT token_id, scene_id FROM tokens WHERE actor_id = $1",
        actor_id
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap_or_default();
    let mut announced = std::collections::HashSet::new();
    for row in placed {
        if !announced.insert(row.scene_id) {
            continue;
        }
        let _ = record_world_event_pg(
            conn,
            world_id,
            EVENT_CODE_TOKEN_CHANGED,
            Some(serde_json::json!({
                "action": "updated",
                "token_id": row.token_id,
                "scene_id": row.scene_id,
            })),
            user_id,
        )
        .await;
    }
}

/// Spec 126 T021: sources, levels, implications, and a check under them.
#[cfg(test)]
#[path = "actor_conditions_tests.rs"]
mod tests;
