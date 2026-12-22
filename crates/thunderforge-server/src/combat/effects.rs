//! Active effects (spec 126 R9, O2): what a source keeps running on the
//! board after its save — the conditions it holds (keyed to it by
//! `source_key`), the save it repeats at a turn's end, how long it lasts,
//! and whether its caster is concentrating on it.
//!
//! An effect is `active` until it ends, once: on its own when its duration
//! runs out at a turn boundary (said in the play log, never offered), by a
//! person, when its caster's concentration is lost or replaced, or when the
//! caster is incapacitated (offered, since a person may rule otherwise).
//! Ending it removes every condition it holds and leaves its awaited saves
//! unrolled.

use rand::Rng;
use serde_json::Value;
use thunderforge_rules::block::{DcRule, Duration, Outcome, SaveDecl, TurnBoundary};
use thunderforge_rules::conditions::restrictions;
use thunderforge_rules::manifest::Restriction;
use thunderforge_rules::saves as rules_saves;
use uuid::Uuid;

use crate::combat::attack::FightRefusal;
use crate::combat::records::*;
use crate::combat::save::{
    CAUSE_CONCENTRATION, CAUSE_REPEAT, SAVE_AWAITING, SAVE_NEEDS_MODIFIER, SAVE_NOT_ROLLED,
    SaveContext, Settle, settle_target_pg, world_rules_pg,
};
use crate::world_events::{
    EVENT_CODE_EFFECT_CHANGED, effect_changed_payload, record_world_event_pg,
};

pub const EFFECT_ACTIVE: &str = "active";
pub const EFFECT_ENDED: &str = "ended";
pub const ENDED_DURATION: &str = "duration";
pub const ENDED_CONCENTRATION_LOST: &str = "concentration_lost";
pub const ENDED_CONCENTRATION_REPLACED: &str = "concentration_replaced";
pub const ENDED_INCAPACITATED: &str = "incapacitated";
pub const ENDED_BY_PERSON: &str = "by_person";
pub const ENDED_SAVED: &str = "saved";
/// Fixed refusal (contracts/graphql.md).
pub const EFFECT_ALREADY_ENDED: &str = "That effect has already ended (EFFECT_ALREADY_ENDED)";

#[derive(Debug, Clone)]
pub struct EffectRecord {
    pub id: Uuid,
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub caster_token_id: Option<Uuid>,
    pub caster_actor_id: Option<Uuid>,
    pub ability_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub name: String,
    pub concentration: bool,
    pub combat_id: Option<Uuid>,
    pub ends_round: Option<i32>,
    pub ends_combatant_id: Option<Uuid>,
    pub ends_at: Option<String>,
    pub ends_wall_clock: Option<chrono::NaiveDateTime>,
    pub repeat: Option<Value>,
    pub status: String,
    pub ended_reason: Option<String>,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

pub async fn effect_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<EffectRecord>, sqlx::Error> {
    sqlx::query_as!(
        EffectRecord,
        "SELECT id, world_id, scene_id, caster_token_id, caster_actor_id, ability_id, item_id,
                name, concentration, combat_id, ends_round, ends_combatant_id, ends_at,
                ends_wall_clock, repeat, status, ended_reason, created_by, updated_by,
                created_at, updated_at
         FROM world_active_effects WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// A scene's effects: every active one, and those ended in the last hour,
/// newest first (the play log names an ending, O2).
pub async fn scene_effects_pg(
    conn: &mut sqlx::PgConnection,
    scene_id: Uuid,
) -> Result<Vec<EffectRecord>, sqlx::Error> {
    sqlx::query_as!(
        EffectRecord,
        "SELECT id, world_id, scene_id, caster_token_id, caster_actor_id, ability_id, item_id,
                name, concentration, combat_id, ends_round, ends_combatant_id, ends_at,
                ends_wall_clock, repeat, status, ended_reason, created_by, updated_by,
                created_at, updated_at
         FROM world_active_effects
         WHERE scene_id = $1
           AND (status = 'active' OR updated_at > (CURRENT_TIMESTAMP AT TIME ZONE 'UTC') - INTERVAL '1 hour')
         ORDER BY updated_at DESC, id DESC LIMIT 50",
        scene_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// What starting an effect needs.
pub struct NewEffect {
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub caster_token_id: Option<Uuid>,
    pub caster_actor_id: Option<Uuid>,
    pub ability_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub name: String,
    pub concentration: bool,
    pub duration: Option<Duration>,
    pub repeat: Option<Value>,
    pub user_id: Uuid,
}

/// Start an effect. A new concentration effect ends the caster's previous
/// one (`concentration_replaced`). A duration counted in turns is pinned to
/// the caster's place in the running turn order; with none, it is shown and
/// ended by people (edge case).
pub async fn start_effect_pg(
    conn: &mut sqlx::PgConnection,
    effect: &NewEffect,
) -> Result<Uuid, FightRefusal> {
    if effect.concentration
        && let Some(actor) = effect.caster_actor_id
    {
        let previous = sqlx::query_scalar!(
            "SELECT id FROM world_active_effects
             WHERE caster_actor_id = $1 AND status = 'active' AND concentration",
            actor
        )
        .fetch_all(&mut *conn)
        .await?;
        for id in previous {
            end_effect_pg(&mut *conn, id, ENDED_CONCENTRATION_REPLACED, effect.user_id).await?;
        }
    }
    let combat = sqlx::query!(
        "SELECT c.id, c.round,
                (SELECT b.id FROM world_combatants b
                  WHERE b.combat_id = c.id AND b.token_id = $2 LIMIT 1) AS caster_combatant
         FROM world_combats c
         WHERE c.scene_id = $1 AND c.ended_at IS NULL
         ORDER BY c.created_at DESC LIMIT 1",
        effect.scene_id,
        effect.caster_token_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    let now = chrono::Utc::now().naive_utc();
    let (combat_id, round, combatant) = match &combat {
        Some(c) => (Some(c.id), Some(c.round), c.caster_combatant),
        None => (None, None, None),
    };
    let (ends_round, ends_at, ends_wall_clock) = match (effect.duration, round, combatant) {
        (Some(Duration::Rounds { rounds }), Some(round), Some(_)) => {
            (Some(round + rounds as i32), Some("start"), None)
        }
        (Some(Duration::Until { until }), Some(round), Some(_)) => (
            Some(round + 1),
            Some(match until {
                TurnBoundary::EndOfNextTurn => "end",
                TurnBoundary::StartOfNextTurn => "start",
            }),
            None,
        ),
        (Some(Duration::Minutes { minutes }), _, _) => (
            None,
            None,
            Some(now + chrono::Duration::minutes(i64::from(minutes))),
        ),
        _ => (None, None, None),
    };
    let ends_combatant = ends_round.and(combatant);
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_active_effects (id, world_id, scene_id, caster_token_id,
             caster_actor_id, ability_id, item_id, name, concentration, combat_id, ends_round,
             ends_combatant_id, ends_at, ends_wall_clock, repeat, status, created_by, updated_by,
             created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, 'active',
             $16, $16, $17, $17)",
        id,
        effect.world_id,
        effect.scene_id,
        effect.caster_token_id,
        effect.caster_actor_id,
        effect.ability_id,
        effect.item_id,
        effect.name,
        effect.concentration,
        combat_id,
        ends_round,
        ends_combatant,
        ends_at,
        ends_wall_clock,
        effect.repeat,
        effect.user_id,
        now,
    )
    .execute(&mut *conn)
    .await?;
    record_world_event_pg(
        &mut *conn,
        effect.world_id,
        EVENT_CODE_EFFECT_CHANGED,
        Some(effect_changed_payload(id)),
        effect.user_id,
    )
    .await
    .map_err(|_| FightRefusal::Failed("Failed to record the effect".to_string()))?;
    Ok(id)
}

/// End an effect once, for `reason`: its conditions go, its awaited saves
/// are not rolled, and the table is told.
pub async fn end_effect_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
    reason: &str,
    user_id: Uuid,
) -> Result<EffectRecord, FightRefusal> {
    let now = chrono::Utc::now().naive_utc();
    let ended = sqlx::query_as!(
        EffectRecord,
        "UPDATE world_active_effects
         SET status = 'ended', ended_reason = $2, updated_by = $3, updated_at = $4
         WHERE id = $1 AND status = 'active'
         RETURNING id, world_id, scene_id, caster_token_id, caster_actor_id, ability_id, item_id,
                   name, concentration, combat_id, ends_round, ends_combatant_id, ends_at,
                   ends_wall_clock, repeat, status, ended_reason, created_by, updated_by,
                   created_at, updated_at",
        id,
        reason,
        user_id,
        now,
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(ended) = ended else {
        return Err(match effect_pg(&mut *conn, id).await? {
            Some(_) => FightRefusal::Invalid(EFFECT_ALREADY_ENDED.to_string()),
            None => FightRefusal::NotFound("That effect is not there".to_string()),
        });
    };
    let actors: Vec<Uuid> = sqlx::query_scalar!(
        "DELETE FROM world_actor_conditions WHERE source_key = $1 RETURNING actor_id",
        id.to_string()
    )
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE world_saves SET status = $2, updated_by = $3, updated_at = $4
         WHERE effect_id = $1 AND status IN ($5, $6)",
        id,
        SAVE_NOT_ROLLED,
        user_id,
        now,
        SAVE_AWAITING,
        SAVE_NEEDS_MODIFIER,
    )
    .execute(&mut *conn)
    .await?;
    for actor in actors {
        crate::actor_conditions::announce_changed_pg(&mut *conn, ended.world_id, actor, user_id)
            .await;
    }
    record_world_event_pg(
        &mut *conn,
        ended.world_id,
        EVENT_CODE_EFFECT_CHANGED,
        Some(effect_changed_payload(id)),
        user_id,
    )
    .await
    .map_err(|_| FightRefusal::Failed("Failed to record the effect".to_string()))?;
    Ok(ended)
}

/// The boundary between `ended`'s turn and `started`'s (combatant ids), in
/// the combat's current round, as `advanceTurn` crosses it.
pub async fn turn_boundary_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    combat_id: Uuid,
    ended: Option<Uuid>,
    started: Option<Uuid>,
    user_id: Uuid,
    rng: &mut R,
) -> Result<(), FightRefusal> {
    let round = sqlx::query_scalar!("SELECT round FROM world_combats WHERE id = $1", combat_id)
        .fetch_one(&mut *conn)
        .await?;
    turn_boundary_rounds_pg(
        conn,
        systems_dir,
        combat_id,
        ended,
        round,
        started,
        round,
        user_id,
        rng,
    )
    .await
}

/// [`turn_boundary_pg`] with the round of each side given: a turn that ends
/// a round is followed by one in the next.
#[allow(clippy::too_many_arguments)]
pub async fn turn_boundary_rounds_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    combat_id: Uuid,
    ended: Option<Uuid>,
    ended_round: i32,
    started: Option<Uuid>,
    started_round: i32,
    user_id: Uuid,
    rng: &mut R,
) -> Result<(), FightRefusal> {
    for (combatant, round, at) in [
        (ended, ended_round, "end"),
        (started, started_round, "start"),
    ] {
        let Some(combatant) = combatant else {
            continue;
        };
        // Durations that end here end on their own (O2).
        let due = sqlx::query_scalar!(
            "SELECT id FROM world_active_effects
             WHERE combat_id = $1 AND status = 'active' AND ends_combatant_id = $2
               AND ends_at = $3 AND ends_round <= $4",
            combat_id,
            combatant,
            at,
            round,
        )
        .fetch_all(&mut *conn)
        .await?;
        for id in due {
            end_effect_pg(&mut *conn, id, ENDED_DURATION, user_id).await?;
        }
        // Saves repeated at this boundary by the creature whose turn it is.
        repeat_saves_pg(conn, systems_dir, combatant, at, user_id, rng).await?;
    }
    Ok(())
}

async fn repeat_saves_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    combatant: Uuid,
    at: &str,
    user_id: Uuid,
    rng: &mut R,
) -> Result<(), FightRefusal> {
    let Some(who) = sqlx::query!(
        "SELECT b.token_id, COALESCE(t.actor_id, b.actor_id) AS actor_id
         FROM world_combatants b LEFT JOIN tokens t ON t.token_id = b.token_id
         WHERE b.id = $1",
        combatant
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(());
    };
    let (Some(token), Some(actor)) = (who.token_id, who.actor_id) else {
        return Ok(());
    };
    let wanted = if at == "end" {
        "end_of_turn"
    } else {
        "start_of_turn"
    };
    let effects = sqlx::query!(
        "SELECT DISTINCT e.id, e.world_id, e.scene_id, e.name, e.repeat
         FROM world_active_effects e
         JOIN world_actor_conditions c ON c.source_key = e.id::text AND c.actor_id = $1
         WHERE e.status = 'active' AND e.repeat ->> 'at' = $2",
        actor,
        wanted,
    )
    .fetch_all(&mut *conn)
    .await?;
    for effect in effects {
        let Some(repeat) = effect.repeat else {
            continue;
        };
        let (Some(ability), Some(dc)) = (
            repeat.get("ability").and_then(Value::as_str),
            repeat.get("dc").and_then(Value::as_i64),
        ) else {
            continue;
        };
        let world = world_rules_pg(&mut *conn, systems_dir, effect.world_id).await?;
        let Some(saves) = world.rules.saves.clone() else {
            continue;
        };
        let decl = SaveDecl {
            ability: ability.to_string(),
            dc: DcRule::Fixed { fixed: dc as i32 },
            on_fail: Outcome::default(),
            on_success: Outcome::default(),
        };
        let in_force =
            crate::actor_conditions::effective_by_actors_pg(&mut *conn, systems_dir, &[actor])
                .await?
                .remove(&actor)
                .unwrap_or_default();
        let ctx = SaveContext {
            world_id: effect.world_id,
            scene_id: effect.scene_id,
            system_id: &world.system_id,
            saves: &saves,
            rules: &world.rules,
            decl: &decl,
            dc: dc as i32,
            cause: CAUSE_REPEAT,
            source_name: &effect.name,
            effect_id: Some(effect.id),
            action_id: Uuid::now_v7(),
            visibility: "everyone",
            damage: None,
            damage_parts: None,
            user_id,
            auto_apply: world.auto_apply,
            players_roll: world.players_roll,
        };
        settle_target_pg(
            conn,
            systems_dir,
            &ctx,
            token,
            None,
            &in_force,
            Settle::Now,
            rng,
        )
        .await?;
    }
    Ok(())
}

/// After damage lands on `token`: a creature concentrating rolls the
/// system's concentration save; failure offers the effect's end to its
/// controller (R9).
pub async fn after_damage_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    token: Uuid,
    damage: i32,
    user_id: Uuid,
    rng: &mut R,
) -> Result<(), FightRefusal> {
    if damage <= 0 {
        return Ok(());
    }
    let Some(actor) = sqlx::query_scalar!("SELECT actor_id FROM tokens WHERE token_id = $1", token)
        .fetch_optional(&mut *conn)
        .await?
        .flatten()
    else {
        return Ok(());
    };
    let Some(effect) = sqlx::query!(
        "SELECT id, world_id, scene_id, name FROM world_active_effects
         WHERE caster_actor_id = $1 AND status = 'active' AND concentration
         ORDER BY created_at DESC LIMIT 1",
        actor
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(());
    };
    let world = world_rules_pg(&mut *conn, systems_dir, effect.world_id).await?;
    let Some(saves) = world.rules.saves.clone() else {
        return Ok(());
    };
    let Some(rule) = saves.concentration.clone() else {
        return Ok(());
    };
    let dc = rules_saves::concentration_dc(&rule.dc, damage);
    let decl = SaveDecl {
        ability: rule.ability.clone(),
        dc: DcRule::Fixed { fixed: dc },
        on_fail: Outcome::default(),
        on_success: Outcome::default(),
    };
    let in_force =
        crate::actor_conditions::effective_by_actors_pg(&mut *conn, systems_dir, &[actor])
            .await?
            .remove(&actor)
            .unwrap_or_default();
    let name = format!("Concentration on {}", effect.name);
    let ctx = SaveContext {
        world_id: effect.world_id,
        scene_id: effect.scene_id,
        system_id: &world.system_id,
        saves: &saves,
        rules: &world.rules,
        decl: &decl,
        dc,
        cause: CAUSE_CONCENTRATION,
        source_name: &name,
        effect_id: Some(effect.id),
        action_id: Uuid::now_v7(),
        visibility: "everyone",
        damage: None,
        damage_parts: None,
        user_id,
        auto_apply: false,
        players_roll: world.players_roll,
    };
    settle_target_pg(
        conn,
        systems_dir,
        &ctx,
        token,
        None,
        &in_force,
        Settle::Now,
        rng,
    )
    .await?;
    Ok(())
}

/// A condition that restricts concentration (5.2.1's Incapacitated) on a
/// concentrating caster offers the end of its effect (R9). Called after any
/// condition is put on `actor`.
pub async fn after_condition_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    actor: Uuid,
    user_id: Uuid,
) -> Result<(), FightRefusal> {
    let in_force =
        crate::actor_conditions::effective_by_actors_pg(&mut *conn, systems_dir, &[actor])
            .await?
            .remove(&actor)
            .unwrap_or_default();
    if !restrictions(&in_force)
        .iter()
        .any(|(r, _)| *r == Restriction::Concentration)
    {
        return Ok(());
    }
    let effects = sqlx::query!(
        "SELECT e.id, e.world_id, e.scene_id, e.caster_token_id
         FROM world_active_effects e
         WHERE e.caster_actor_id = $1 AND e.status = 'active' AND e.concentration
           AND NOT EXISTS (SELECT 1 FROM world_offers o
                           WHERE o.effect_id = e.id AND o.kind = 'effect_end'
                             AND o.status = 'pending')",
        actor
    )
    .fetch_all(&mut *conn)
    .await?;
    let now = chrono::Utc::now().naive_utc();
    for effect in effects {
        let Some(token) = effect.caster_token_id else {
            continue;
        };
        let linked = sqlx::query_scalar!("SELECT linked FROM tokens WHERE token_id = $1", token)
            .fetch_one(&mut *conn)
            .await?;
        let offer = OfferRecord {
            id: Uuid::now_v7(),
            world_id: effect.world_id,
            scene_id: effect.scene_id,
            attack_id: None,
            target_token_id: token,
            target_linked: linked,
            kind: OFFER_EFFECT_END.to_string(),
            amount: 0,
            status: OFFER_PENDING.to_string(),
            resolved_by: None,
            resolved_on_behalf: false,
            resolved_at: None,
            created_by: user_id,
            updated_by: user_id,
            created_at: now,
            updated_at: now,
            rolled_amount: None,
            parts: Some(serde_json::json!({ "reason": ENDED_INCAPACITATED })),
            save_id: None,
            effect_id: Some(effect.id),
            condition_id: None,
            level: None,
        };
        insert_offer_pg(&mut *conn, &offer).await?;
        crate::rules::metrics::offer(OFFER_EFFECT_END, "made");
        let _ = record_world_event_pg(
            &mut *conn,
            effect.world_id,
            crate::world_events::EVENT_CODE_OFFER_CHANGED,
            Some(serde_json::json!({ "offerId": offer.id })),
            user_id,
        )
        .await;
    }
    Ok(())
}

/// Put `condition` on `actor` by hand and then let concentration hear of it.
pub async fn apply_condition_and_check_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    actor: Uuid,
    condition: &str,
    user_id: Uuid,
) -> Result<(), FightRefusal> {
    crate::actor_conditions::apply_pg(&mut *conn, systems_dir, actor, condition, user_id, None)
        .await?;
    after_condition_pg(conn, systems_dir, actor, user_id).await
}

/// Whether `user_id` may end this effect: a Game Master, or whoever
/// controls its caster.
pub async fn may_end_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    effect: &EffectRecord,
) -> Result<bool, sqlx::Error> {
    if crate::auth::world_membership::actor_in_world_pg(
        &mut *conn,
        user_id,
        is_admin,
        effect.world_id,
    )
    .await
    .runs_the_world()
    {
        return Ok(true);
    }
    let Some(token) = effect.caster_token_id else {
        return Ok(false);
    };
    match crate::combat::controllers::token_control_pg(&mut *conn, token).await? {
        Some(control) => {
            crate::combat::controllers::may_move_pg(conn, user_id, is_admin, &control).await
        }
        None => Ok(false),
    }
}

/// `endActiveEffect`: a person ends it (`by_person`), once.
pub async fn end_effect_by_person_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    effect_id: Uuid,
) -> Result<EffectRecord, FightRefusal> {
    use sqlx::Connection as _;
    let effect = effect_pg(&mut *conn, effect_id)
        .await?
        .ok_or_else(|| FightRefusal::NotFound("That effect is not there".to_string()))?;
    crate::play_pause::gate::refuse_if_paused_pg(&mut *conn, effect.world_id)
        .await
        .map_err(FightRefusal::Paused)?;
    if !may_end_pg(&mut *conn, user_id, is_admin, &effect).await? {
        return Err(FightRefusal::NotControlled);
    }
    let mut tx = conn.begin().await?;
    let ended = end_effect_pg(&mut tx, effect_id, ENDED_BY_PERSON, user_id).await?;
    tx.commit().await?;
    Ok(ended)
}
