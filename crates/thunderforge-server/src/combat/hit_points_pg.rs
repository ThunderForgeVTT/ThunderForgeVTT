//! Spec 109: a hit-point change through sqlx, beside the Diesel one in the
//! parent module until that goes (T035). The same statements in the same
//! order, the same locks and the same sentences.

use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use super::{
    DOWNED_BY_HIT_POINTS, HitPointChangeKind, HitPointChangeOutcome, HitPoints, Refusal, apply_to,
    read_hit_points, slot_column, write_hit_points,
};
use crate::combat::manifest::{combat_for_system, slot_key};
use crate::world_events::{
    EVENT_CODE_ACTOR_SHEET_CHANGED, EVENT_CODE_COMBAT_CHANGED, EVENT_CODE_TOKEN_CHANGED,
    record_world_event_pg,
};

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        Refusal(format!("Failed to change hit points: {error}"))
    }
}

/// One statement per column, so
/// every one is a checked query.
pub(crate) async fn write_slot_column_pg(
    conn: &mut PgConnection,
    row_id: Uuid,
    key: &str,
    value: &serde_json::Value,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let now = chrono::Utc::now().naive_utc();
    let done = match key {
        "ability_data" => {
            sqlx::query!(
                "UPDATE world_actor_system_data
                 SET ability_data = $2, updated_by = $3, updated_at = $4 WHERE id = $1",
                row_id,
                value,
                user_id,
                now,
            )
            .execute(&mut *conn)
            .await?
        }
        "resource_data" => {
            sqlx::query!(
                "UPDATE world_actor_system_data
                 SET resource_data = $2, updated_by = $3, updated_at = $4 WHERE id = $1",
                row_id,
                value,
                user_id,
                now,
            )
            .execute(&mut *conn)
            .await?
        }
        "proficiency_data" => {
            sqlx::query!(
                "UPDATE world_actor_system_data
                 SET proficiency_data = $2, updated_by = $3, updated_at = $4 WHERE id = $1",
                row_id,
                value,
                user_id,
                now,
            )
            .execute(&mut *conn)
            .await?
        }
        "trait_data" => {
            sqlx::query!(
                "UPDATE world_actor_system_data
                 SET trait_data = $2, updated_by = $3, updated_at = $4 WHERE id = $1",
                row_id,
                value,
                user_id,
                now,
            )
            .execute(&mut *conn)
            .await?
        }
        "spell_data" => {
            sqlx::query!(
                "UPDATE world_actor_system_data
                 SET spell_data = $2, updated_by = $3, updated_at = $4 WHERE id = $1",
                row_id,
                value,
                user_id,
                now,
            )
            .execute(&mut *conn)
            .await?
        }
        _ => return Err(sqlx::Error::RowNotFound),
    };
    Ok(done.rows_affected())
}

/// `follow_zero` through sqlx.
async fn follow_zero_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    token_id: Uuid,
    linked_actor_id: Option<Uuid>,
    after: HitPoints,
) -> Result<Option<Uuid>, String> {
    let Some(combat_id) = sqlx::query_scalar!(
        "SELECT id FROM world_combats WHERE world_id = $1 AND ended_at IS NULL LIMIT 1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| format!("Failed to load combat: {e}"))?
    else {
        return Ok(None);
    };

    // `actor_id = NULL` matches nothing, which is how a copy opts out of the
    // fallback without a second query shape.
    let now = chrono::Utc::now().naive_utc();
    let changed = if after.current <= 0 {
        // Out. A combatant the Game Master already took down stays theirs:
        // only a combatant still in the fight is marked by hit points.
        sqlx::query!(
            "UPDATE world_combatants
             SET active = false, downed_by = $4, updated_at = $5
             WHERE combat_id = $1
               AND (token_id = $2 OR (token_id IS NULL AND actor_id = $3))
               AND active = true",
            combat_id,
            token_id,
            linked_actor_id,
            DOWNED_BY_HIT_POINTS,
            now,
        )
        .execute(&mut *conn)
        .await
    } else {
        // Back in — but only a combatant hit points took out (FR-022).
        sqlx::query!(
            "UPDATE world_combatants
             SET active = true, downed_by = NULL, updated_at = $5
             WHERE combat_id = $1
               AND (token_id = $2 OR (token_id IS NULL AND actor_id = $3))
               AND downed_by = $4",
            combat_id,
            token_id,
            linked_actor_id,
            DOWNED_BY_HIT_POINTS,
            now,
        )
        .execute(&mut *conn)
        .await
    }
    .map_err(|e| format!("Failed to update combatant: {e}"))?
    .rows_affected();

    if changed == 0 {
        return Ok(None);
    }
    sqlx::query!(
        "UPDATE world_combats SET updated_at = $2 WHERE id = $1",
        combat_id,
        now,
    )
    .execute(&mut *conn)
    .await
    .map_err(|e| format!("Failed to touch combat: {e}"))?;
    Ok(Some(combat_id))
}

/// The transaction of [`apply_hit_point_change_pg`].
async fn change_in_transaction(
    conn: &mut PgConnection,
    systems_dir: &str,
    token_id: Uuid,
    kind: HitPointChangeKind,
    amount: i32,
    user_id: Uuid,
) -> Result<HitPointChangeOutcome, Refusal> {
    let token = sqlx::query!(
        "SELECT t.scene_id, t.actor_id, t.linked, s.world_id
         FROM tokens t JOIN scenes s ON s.scene_id = t.scene_id
         WHERE t.token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| format!("Failed to load token: {e}"))?
    .ok_or_else(|| "Token not found".to_string())?;
    let (scene_id, actor_id, linked, world_id) =
        (token.scene_id, token.actor_id, token.linked, token.world_id);

    // The system is the actor's, else the world's. A copy whose actor was
    // deleted still has a world.
    let actor_system = match actor_id {
        Some(actor_id) => sqlx::query_scalar!(
            "SELECT game_system_id FROM world_actors WHERE id = $1 LIMIT 1",
            actor_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| format!("Failed to load actor: {e}"))?
        .flatten(),
        None => None,
    };
    let system_id = match actor_system {
        Some(id) => id,
        None => sqlx::query_scalar!(
            "SELECT game_system_id FROM worlds WHERE id = $1 LIMIT 1",
            world_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| format!("Failed to load world: {e}"))?
        .ok_or_else(|| "This world has no game system".to_string())?,
    };

    let combat = combat_for_system(systems_dir, &system_id);
    let declared = combat.hit_points.clone().ok_or_else(|| {
        format!("The {system_id} game system declares no hit points, so there is nothing to change")
    })?;
    let key = slot_key(&declared.slot);

    let (before, after, written_actor) = if linked {
        let actor_id =
            actor_id.ok_or_else(|| "That token is not a creature with hit points".to_string())?;
        // The lock. A second change to the same creature waits here until
        // the first commits, then reads what the first left.
        let row = sqlx::query_as!(
            crate::models::ActorSystemData,
            "SELECT id, actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                    trait_data, spell_data, created_by, updated_by, created_at, updated_at
             FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1 FOR UPDATE",
            actor_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| format!("Failed to load hit points: {e}"))?
        .ok_or_else(|| "That creature has no hit points recorded".to_string())?;
        let slot = slot_column(&row, &key)
            .ok_or_else(|| "That creature has no hit points recorded".to_string())?;

        let before = read_hit_points(&slot, &declared)?;
        let after = apply_to(before, kind, amount);
        let written = write_hit_points(&slot, &declared, after);

        crate::systems::validate_actor_system_data(&row.game_system_id, &key, &written)
            .map_err(|e| format!("Validation failed: {e}"))?;
        write_slot_column_pg(conn, row.id, &key, &written, user_id)
            .await
            .map_err(|e| format!("Failed to write hit points: {e}"))?;
        (before, after, Some(actor_id))
    } else {
        // A copy holds a `resource_data`-shaped record and nothing else.
        if key != "resource_data" {
            return Err(format!(
                "The {system_id} game system keeps hit points outside a creature's resources, which a copy does not hold"
            )
            .into());
        }
        // The lock is the token row: copies of one NPC never wait on each
        // other, and never on the NPC.
        let slot = sqlx::query_scalar!(
            "SELECT system_data FROM tokens WHERE token_id = $1 LIMIT 1 FOR UPDATE",
            token_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| format!("Failed to load hit points: {e}"))?
        .ok_or_else(|| "That creature has no hit points recorded".to_string())?;

        let before = read_hit_points(&slot, &declared)?;
        let after = apply_to(before, kind, amount);
        let written = write_hit_points(&slot, &declared, after);

        crate::systems::validate_actor_system_data(&system_id, &key, &written)
            .map_err(|e| format!("Validation failed: {e}"))?;
        sqlx::query!(
            "UPDATE tokens SET system_data = $2, updated_at = $3 WHERE token_id = $1",
            token_id,
            &written,
            chrono::Utc::now().naive_utc(),
        )
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("Failed to write hit points: {e}"))?;
        (before, after, None)
    };

    let combat_changed = follow_zero_pg(conn, world_id, token_id, written_actor, after).await?;

    Ok(HitPointChangeOutcome {
        token_id,
        scene_id,
        actor_id: written_actor,
        world_id,
        before,
        after,
        combat_changed,
        data_type: key,
    })
}

/// Change a creature's hit points.
///
/// Authorization is the caller's: this is the operation, and the Game
/// Master's button, a taken offer and auto-apply each decide for themselves
/// who may reach it. `amount` below zero is refused rather than read as the
/// opposite kind — a negative damage that heals is a bug waiting in a form.
pub async fn apply_hit_point_change_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    token_id: Uuid,
    kind: HitPointChangeKind,
    amount: i32,
    user_id: Uuid,
) -> Result<HitPointChangeOutcome, String> {
    if amount < 0 {
        return Err("An amount of hit points cannot be negative".to_string());
    }

    let outcome: Result<HitPointChangeOutcome, Refusal> = async {
        let mut tx = conn.begin().await?;
        let outcome =
            change_in_transaction(&mut tx, systems_dir, token_id, kind, amount, user_id).await?;
        tx.commit().await?;
        Ok(outcome)
    }
    .await;
    let outcome = outcome.map_err(|Refusal(message)| message)?;

    // After the commit: an event is a nudge to other clients about work that
    // is done, and must never describe a change that rolled back.
    match outcome.actor_id {
        Some(actor_id) => {
            let _ = record_world_event_pg(
                conn,
                outcome.world_id,
                EVENT_CODE_ACTOR_SHEET_CHANGED,
                Some(serde_json::json!({
                    "action": "changed",
                    "actorId": actor_id,
                    "dataType": outcome.data_type,
                })),
                user_id,
            )
            .await;
        }
        None => {
            let _ = record_world_event_pg(
                conn,
                outcome.world_id,
                EVENT_CODE_TOKEN_CHANGED,
                Some(serde_json::json!({
                    "action": "updated",
                    "token_id": outcome.token_id,
                    "scene_id": outcome.scene_id,
                })),
                user_id,
            )
            .await;
        }
    }
    if let Some(combat_id) = outcome.combat_changed {
        let _ = record_world_event_pg(
            conn,
            outcome.world_id,
            EVENT_CODE_COMBAT_CHANGED,
            Some(serde_json::json!({ "combatId": combat_id })),
            user_id,
        )
        .await;
    }

    Ok(outcome)
}
