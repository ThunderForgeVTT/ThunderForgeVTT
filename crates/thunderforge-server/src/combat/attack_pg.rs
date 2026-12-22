//! An attack's database steps. The rules and their order are the parent
//! module's documentation.

use rand::Rng;
use sqlx::Connection as _;
use thunderforge_canvas_core::roll_facets::{RollKind, ShapeInput};
use thunderforge_combat::attack::roll;
use thunderforge_dice::{PlaceholderBindings, ResolutionKind, RollResolution};
use uuid::Uuid;

use super::{
    ActionCost, AttackPreview, AttackRequest, Attacker, FightRefusal, MadeAttack, Settled,
    target_of,
};
use crate::combat::attack_hit::{DamageShape, HitContext, roll_hit_damage_pg, settle_hit_pg};
use crate::combat::controllers::{may_act_for_pg, token_control_pg};
use crate::combat::hit_points::slot_column;
use crate::combat::manifest::{combat_for_system, slot_key};
use crate::combat::reach::{Measured, Reach, SceneMeasure};
use crate::combat::records::*;
use crate::combat::turn::{TurnCheck, running_combat_pg, turn_check_pg};
use crate::combat::weapon::{Part, find_weapon_pg, parts_of_pg};
use crate::graphql::mutations_roll::MAX_ROLL_LABEL;
use crate::models::NewRollRecord;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::rolls::facets::{RollMeta, shape_roll, sheet_of_pg};
use crate::rolls::visibility::Visibility;
use crate::world_events::{
    EVENT_CODE_ATTACK_MADE, EVENT_CODE_ROLL_MADE, record_world_event_pg, roll_event_payload,
};

/// A token's name as the server knows it: its own label, else its actor's.
pub async fn token_label_pg(
    conn: &mut sqlx::PgConnection,
    token_id: Uuid,
) -> Result<String, sqlx::Error> {
    let token = sqlx::query!(
        "SELECT metadata, actor_id FROM tokens WHERE token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_one(&mut *conn)
    .await?;
    if let Some(label) = crate::graphql::types_scene::written_label(token.metadata.as_ref()) {
        return Ok(label);
    }
    let actor_label = match token.actor_id {
        Some(actor_id) => {
            sqlx::query_scalar!(
                "SELECT label FROM world_actors WHERE id = $1 LIMIT 1",
                actor_id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        None => None,
    };
    Ok(actor_label
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| "Unnamed creature".to_string()))
}

/// The target's defence, as its pack declares it (research R3).
///
/// Read from the actor's sheet for a linked token, and for a copy too: a copy
/// holds a `resource_data`-shaped record of its hit points and nothing else
/// (ADR-102), so its armour is its NPC's. A copy of an NPC that is gone has no
/// defence, and nor has a marker with no actor.
pub async fn defence_of_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_system: Option<&str>,
    target_token_id: Uuid,
) -> Result<Option<i32>, sqlx::Error> {
    let token = sqlx::query!(
        "SELECT actor_id, linked, system_data FROM tokens WHERE token_id = $1 LIMIT 1",
        target_token_id
    )
    .fetch_one(&mut *conn)
    .await?;

    let actor_system = match token.actor_id {
        Some(actor_id) => sqlx::query_scalar!(
            "SELECT game_system_id FROM world_actors WHERE id = $1 LIMIT 1",
            actor_id
        )
        .fetch_optional(&mut *conn)
        .await?
        .flatten(),
        None => None,
    };
    let Some(system_id) = actor_system.or_else(|| world_system.map(str::to_string)) else {
        return Ok(None);
    };
    let Some(declared) = combat_for_system(systems_dir, &system_id).defence.clone() else {
        return Ok(None);
    };
    let key = slot_key(&declared.slot);
    let read = |slot: &serde_json::Value| {
        slot.get(&declared.field)
            .and_then(|v| v.as_i64())
            .map(|v| v.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
    };

    // A pack that keeps its defence among a creature's resources: a copy has
    // its own.
    if key == "resource_data" && !token.linked {
        return Ok(token.system_data.as_ref().and_then(read));
    }
    let Some(actor_id) = token.actor_id else {
        return Ok(None);
    };
    let row = sqlx::query_as!(
        crate::models::ActorSystemData,
        "SELECT id, actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                trait_data, spell_data, created_by, updated_by, created_at, updated_at
         FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row
        .and_then(|row| slot_column(&row, &key))
        .as_ref()
        .and_then(read))
}

/// Write one roll record, answering its id (the sqlx insert of
/// `NewRollRecord`, as `graphql::mutations_roll` writes it).
pub(crate) async fn insert_roll_record_pg(
    conn: &mut sqlx::PgConnection,
    record: &NewRollRecord,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO world_roll_records
             (world_id, triggered_by, formula, bindings, detail, result_kind, result_value,
              outcome, visibility, label, actor_id, roll_kind, check_id, facets, reroll_of,
              reroll_spent, speaker_token_id, speaker_label, source)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18,
                 $19)
         RETURNING id",
        record.world_id,
        record.triggered_by,
        record.formula,
        record.bindings,
        record.detail,
        record.result_kind,
        record.result_value,
        record.outcome,
        record.visibility,
        record.label,
        record.actor_id,
        record.roll_kind,
        record.check_id,
        &record.facets as &[Option<String>],
        record.reroll_of,
        record.reroll_spent,
        record.speaker_token_id,
        record.speaker_label,
        record.source,
    )
    .fetch_one(&mut *conn)
    .await
}

/// Roll a formula and keep it as a roll record, inside the caller's
/// transaction. The same record `rollDice` writes (ADR-044): an attack's rolls
/// are ordinary rolls, linked from the attack. Spec 081: and like every roll,
/// the table hears of it — in the open, since attacks stay public.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn roll_and_record_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    user_id: Uuid,
    source: &str,
    label: &str,
    bindings: &PlaceholderBindings,
    meta: RollMeta,
    rng: &mut R,
) -> Result<(Uuid, RollResolution, f64), FightRefusal> {
    let (resolution, _) = roll(source, bindings, rng).map_err(FightRefusal::Invalid)?;
    let (kind, value) = match resolution.kind {
        ResolutionKind::Total(v) => ("total", v),
        ResolutionKind::SuccessCount(n) => ("success_count", n as f64),
    };
    let detail = serde_json::to_value(&resolution)
        .map_err(|_| FightRefusal::Failed("Failed to record the roll".to_string()))?;
    let mut record = NewRollRecord {
        bindings: if bindings.is_empty() {
            None
        } else {
            serde_json::to_value(bindings).ok()
        },
        visibility: Visibility::Everyone.as_str().to_string(),
        label: Some(label.chars().take(MAX_ROLL_LABEL).collect()),
        ..NewRollRecord::plain(
            world_id,
            user_id,
            resolution.formula.clone(),
            detail,
            kind,
            value,
        )
    };
    meta.write_to(&mut record);
    let id = insert_roll_record_pg(&mut *conn, &record).await?;
    record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_ROLL_MADE,
        Some(roll_event_payload(id, Visibility::Everyone)),
        user_id,
    )
    .await
    .map_err(|_| FightRefusal::Failed("Failed to record the roll".to_string()))?;
    Ok((id, resolution, value))
}

/// Measure every part of an attack against its target, with the scene loaded
/// once. The one measurement `make_attack` records and `preview_attack` warns
/// with.
async fn measure_parts_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    attacker: Uuid,
    parts: &[Part],
    target_for: impl Fn(usize) -> Option<Uuid>,
) -> Result<(Vec<Measured>, String), sqlx::Error> {
    let mut tokens_needed = vec![attacker];
    tokens_needed.extend((0..parts.len()).filter_map(&target_for));
    let needs_walls = parts.iter().any(|part| part.reach.needs_line_of_sight);
    let scene =
        SceneMeasure::load_pg(conn, systems_dir, scene_id, &tokens_needed, needs_walls).await?;
    let measured = parts
        .iter()
        .enumerate()
        .map(|(index, part)| scene.measure(attacker, target_for(index), &part.reach))
        .collect();
    Ok((measured, scene.unit_label().to_string()))
}

async fn scene_of_token_pg(
    conn: &mut sqlx::PgConnection,
    token_id: Uuid,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT scene_id FROM tokens WHERE token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_one(&mut *conn)
    .await
}

/// The sqlx form.
pub async fn preview_attack_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    request: &AttackRequest,
) -> Result<AttackPreview, FightRefusal> {
    let attacker_token_id = match request.attacker {
        Attacker::Token(token_id) => token_id,
        Attacker::Lair(combatant_id) => {
            return crate::combat::lair::preview_lair_action_pg(
                conn,
                user_id,
                is_admin,
                combatant_id,
            )
            .await;
        }
    };
    let control = token_control_pg(&mut *conn, attacker_token_id)
        .await?
        .ok_or_else(|| FightRefusal::NotFound("That creature is not on the board".to_string()))?;
    let actor = crate::auth::world_membership::actor_in_world_pg(
        &mut *conn,
        user_id,
        is_admin,
        control.world_id,
    )
    .await;
    if actor.role.is_none() && !is_admin {
        return Err(FightRefusal::NotControlled);
    }
    let scene_id = scene_of_token_pg(&mut *conn, attacker_token_id).await?;
    let turn = if request.action_cost == Some(ActionCost::Reaction) {
        TurnCheck {
            allowed: true,
            active_label: None,
        }
    } else {
        turn_check_pg(&mut *conn, scene_id, attacker_token_id, user_id, is_admin).await?
    };
    // The turn is answered whatever else happens: it is the one thing that
    // refuses, and a warning about reach must never stand in front of it.
    let mut preview = AttackPreview {
        distance: None,
        flags: Vec::new(),
        turn,
        reach: Reach::default(),
        unit_label: String::new(),
    };
    let runs_the_world = crate::auth::world_membership::actor_in_world_pg(
        &mut *conn,
        user_id,
        is_admin,
        control.world_id,
    )
    .await
    .runs_the_world();
    // Something `make_attack` would refuse as not there, or not an attack,
    // has nothing to measure; the attempt says why when it is made.
    let Ok(weapon) = find_weapon_pg(
        &mut *conn,
        control.world_id,
        control.actor_id,
        runs_the_world,
        request.ability_id,
        request.item_id,
    )
    .await
    else {
        return Ok(preview);
    };
    let Ok(parts) = parts_of_pg(&mut *conn, control.world_id, control.actor_id, &weapon).await
    else {
        return Ok(preview);
    };
    let (measured, unit_label) = measure_parts_pg(
        &mut *conn,
        systems_dir,
        scene_id,
        attacker_token_id,
        &parts,
        |index| target_of(request, index),
    )
    .await?;
    preview.distance = measured.first().and_then(|m| m.distance);
    for flag in measured.into_iter().flat_map(|m| m.flags) {
        if !preview.flags.contains(&flag) {
            preview.flags.push(flag);
        }
    }
    // C9, FR-051: warned, like reach, and made anyway.
    let cost = request.action_cost.unwrap_or_else(|| weapon.action_cost());
    let (attacker, dir, legendary) = (attacker_token_id, systems_dir, weapon.legendary_cost());
    for flag in crate::combat::budget::attack_would_flag_pg(
        &mut *conn, dir, scene_id, attacker, cost, legendary,
    )
    .await?
    {
        preview.flags.push(flag.to_string());
    }
    preview.reach = parts.first().map(|p| p.reach).unwrap_or_default();
    preview.unit_label = unit_label;
    Ok(preview)
}

/// Make an attack. See the module documentation for the order of its rules.
/// A lair's action is `combat::lair`'s.
pub async fn make_attack_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    request: &AttackRequest,
    rng: &mut R,
) -> Result<MadeAttack, FightRefusal> {
    make_attack_from_pg(
        conn,
        systems_dir,
        user_id,
        is_admin,
        request,
        crate::rolls::facets::RollSource::App,
        rng,
    )
    .await
}

/// [`make_attack_pg`], saying where it was asked from (spec 123: Discord).
pub async fn make_attack_from_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    request: &AttackRequest,
    source: crate::rolls::facets::RollSource,
    rng: &mut R,
) -> Result<MadeAttack, FightRefusal> {
    let attacker_token_id = match request.attacker {
        Attacker::Token(token_id) => token_id,
        Attacker::Lair(combatant_id) => {
            return crate::combat::lair::make_lair_action_pg(
                conn,
                systems_dir,
                user_id,
                is_admin,
                combatant_id,
                request,
                rng,
            )
            .await;
        }
    };
    let control = token_control_pg(&mut *conn, attacker_token_id)
        .await?
        .ok_or_else(|| FightRefusal::NotFound("That creature is not on the board".to_string()))?;
    let world_id = control.world_id;

    // C10.
    refuse_if_paused_pg(&mut *conn, world_id)
        .await
        .map_err(FightRefusal::Paused)?;

    // C2.
    if !may_act_for_pg(&mut *conn, user_id, is_admin, &control).await? {
        return Err(FightRefusal::NotControlled);
    }
    let runs_the_world =
        crate::auth::world_membership::actor_in_world_pg(&mut *conn, user_id, is_admin, world_id)
            .await
            .runs_the_world();

    let scene_id = scene_of_token_pg(&mut *conn, attacker_token_id).await?;

    let weapon = find_weapon_pg(
        &mut *conn,
        world_id,
        control.actor_id,
        runs_the_world,
        request.ability_id,
        request.item_id,
    )
    .await?;
    let action_cost = request.action_cost.unwrap_or_else(|| weapon.action_cost());

    // C1. A reaction is taken between turns; a Game Master is never held.
    if action_cost != ActionCost::Reaction {
        let check =
            turn_check_pg(&mut *conn, scene_id, attacker_token_id, user_id, is_admin).await?;
        if let Some(sentence) = check.refusal() {
            return Err(FightRefusal::NotYourTurn(sentence));
        }
    }

    let parts = parts_of_pg(&mut *conn, world_id, control.actor_id, &weapon).await?;
    targets_on_scene_pg(&mut *conn, request, parts.len(), scene_id).await?;

    let attacker_label = token_label_pg(&mut *conn, attacker_token_id).await?;
    // Reach, range and line of sight: flags, never refusals (C3). Measured
    // before anything is written, where each creature stands now.
    let (measured, _) = measure_parts_pg(
        &mut *conn,
        systems_dir,
        scene_id,
        attacker_token_id,
        &parts,
        |index| target_of(request, index),
    )
    .await?;

    record_attack_pg(
        conn,
        systems_dir,
        user_id,
        request,
        Settled {
            world_id,
            scene_id,
            attacker_token_id: Some(attacker_token_id),
            attacker_kind: KIND_CREATURE,
            attacker_actor_id: control.actor_id,
            attacker_label,
            measured,
            action_cost,
            legendary_cost: weapon.legendary_cost(),
            parts,
            source,
        },
        rng,
    )
    .await
}

/// Every target is on this scene, checked before anything is rolled.
pub(crate) async fn targets_on_scene_pg(
    conn: &mut sqlx::PgConnection,
    request: &AttackRequest,
    parts: usize,
    scene_id: Uuid,
) -> Result<(), FightRefusal> {
    for index in 0..parts {
        if let Some(target) = target_of(request, index) {
            let on_scene = sqlx::query_scalar!(
                "SELECT scene_id FROM tokens WHERE token_id = $1 LIMIT 1",
                target
            )
            .fetch_optional(&mut *conn)
            .await?;
            if on_scene != Some(scene_id) {
                return Err(FightRefusal::NotFound(
                    "That target is not on this scene".to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// Roll, judge, record and offer, in one transaction: steps 4 to 9 of the
/// module documentation, for a creature's attack and a lair's action alike.
pub(crate) async fn record_attack_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    request: &AttackRequest,
    settled: Settled,
    rng: &mut R,
) -> Result<MadeAttack, FightRefusal> {
    let Settled {
        world_id,
        scene_id,
        attacker_token_id,
        attacker_kind,
        attacker_actor_id,
        attacker_label,
        parts,
        measured,
        action_cost,
        legendary_cost,
        source,
    } = settled;
    let target_for = |index: usize| target_of(request, index);
    let bindings: PlaceholderBindings = request.bindings.iter().cloned().collect();

    let mut tx = conn.begin().await?;
    let world = sqlx::query!(
        "SELECT game_system_id, auto_apply_npc_damage FROM worlds WHERE id = $1 LIMIT 1",
        world_id
    )
    .fetch_one(&mut *tx)
    .await?;
    let (world_system, world_auto_apply) = (world.game_system_id, world.auto_apply_npc_damage);
    let combat = running_combat_pg(&mut tx, world_id, scene_id).await?;
    let effective_auto_apply = combat
        .and_then(|(_, override_)| override_)
        .unwrap_or(world_auto_apply);
    // C9: one spend for the whole attack, every part of a multiattack
    // included (FR-044); an overspend, or a legendary action on the
    // creature's own turn, flags each part and refuses nothing.
    let spend_flags = match attacker_token_id {
        Some(attacker) => {
            crate::combat::budget::spend_for_attack_pg(
                &mut tx,
                systems_dir,
                scene_id,
                attacker,
                action_cost,
                legendary_cost,
                user_id,
            )
            .await?
        }
        None => Vec::new(),
    };
    let mut made = MadeAttack {
        world_id,
        scene_id,
        attack_ids: Vec::new(),
        offer_ids: Vec::new(),
    };
    let now = chrono::Utc::now().naive_utc();
    // Spec 084: each to-hit is shaped by the attacker's sheet.
    let system_id = world_system.clone().unwrap_or_default();
    let trait_data = match attacker_actor_id {
        Some(actor_id) => sheet_of_pg(&mut tx, actor_id).await?,
        None => serde_json::Value::Null,
    };
    // Spec 126: both sides' conditions, the system's critical rule and the
    // world's critical damage mode, read once for the whole attack.
    let rules = crate::rules::attack::AttackRules::load_pg(
        &mut tx,
        systems_dir,
        world_id,
        world_system.as_deref(),
        attacker_actor_id,
        &(0..parts.len()).filter_map(target_for).collect::<Vec<_>>(),
    )
    .await?;
    let forbidden = rules.forbidden(action_cost);
    let meta = |roll_kind, facets| RollMeta {
        actor_id: attacker_actor_id,
        roll_kind: Some(roll_kind),
        facets,
        source,
        ..RollMeta::default()
    };

    for (index, part) in parts.iter().enumerate() {
        let target = target_for(index);
        let modification = rules.modify_to_hit(
            target,
            measured[index].distance,
            request.declared_within_feet,
        );
        let advantage = rules.advantage(&system_id, request.advantage, &modification);
        let shaped = shape_roll(
            &system_id,
            ShapeInput {
                kind: RollKind::ToHit,
                formula: &part.to_hit,
                trait_data: &trait_data,
                advantage,
                melee: false,
                item_properties: &[],
            },
        )
        .map_err(FightRefusal::Invalid)?;
        let formula = crate::rules::attack::with_penalty(&shaped.formula, modification.penalty);
        let mut facets = shaped.facets;
        facets.extend(crate::rules::attack::attack_reason_facets(&modification));
        let (to_hit_roll_id, to_hit, total) = roll_and_record_pg(
            &mut tx,
            world_id,
            user_id,
            &formula,
            &part.name,
            &bindings,
            meta(RollKind::ToHit, facets),
            rng,
        )
        .await?;

        let defence = match target {
            Some(target) => {
                defence_of_pg(&mut tx, systems_dir, world_system.as_deref(), target).await?
            }
            None => None,
        };
        let widening = rules.widening_pg(&mut tx, part).await?;
        let (outcome, critical_reasons) = rules.judge(
            target.is_some(),
            defence,
            total,
            &to_hit,
            widening,
            &modification,
        );
        crate::rules::attack::add_facets_pg(&mut tx, to_hit_roll_id, &critical_reasons).await?;
        let Measured {
            distance,
            mut flags,
        } = measured[index].clone();
        flags.extend(spend_flags.iter().map(|flag| flag.to_string()));
        flags.extend(crate::combat::attack::condition_flags(&modification));
        flags.extend(forbidden.iter().cloned());

        let damage = if outcome == OUTCOME_HIT || outcome == OUTCOME_CRITICAL {
            let melee = thunderforge_combat::reach::is_melee(distance, &part.reach);
            let shape = DamageShape {
                system_id: &system_id,
                trait_data: &trait_data,
                melee,
                critical: (outcome == OUTCOME_CRITICAL)
                    .then_some(rules.critical_mode())
                    .flatten(),
            };
            let meta = meta(RollKind::Damage, Vec::new());
            roll_hit_damage_pg(
                &mut tx, world_id, user_id, part, &bindings, shape, meta, rng,
            )
            .await?
        } else {
            None
        };

        let attack_id = Uuid::now_v7();
        let target_label = match target {
            Some(target) => Some(token_label_pg(&mut tx, target).await?),
            None => None,
        };
        insert_attack_pg(
            &mut tx,
            &AttackRecord {
                id: attack_id,
                world_id,
                scene_id,
                combat_id: combat.map(|(id, _)| id),
                attacker_token_id,
                target_token_id: target,
                attacker_label: attacker_label.clone(),
                target_label,
                ability_id: part.ability_id,
                item_id: part.item_id,
                ability_name: part.name.clone(),
                multiattack_of: made.attack_ids.first().copied(),
                to_hit_roll_id: Some(to_hit_roll_id),
                damage_roll_id: damage.as_ref().map(|(id, _, _)| *id),
                defence,
                outcome: outcome.to_string(),
                distance,
                flags: flags.iter().cloned().map(Some).collect(),
                action_cost: action_cost.as_db_str().to_string(),
                created_by: user_id,
                updated_by: user_id,
                created_at: now,
                updated_at: now,
                attacker_kind: attacker_kind.to_string(),
                reroll_of: None,
            },
        )
        .await?;
        made.attack_ids.push(attack_id);
        let _ = record_world_event_pg(
            &mut tx,
            world_id,
            EVENT_CODE_ATTACK_MADE,
            Some(serde_json::json!({ "attackId": attack_id })),
            user_id,
        )
        .await;

        // C4: a miss, no target, or nothing to take offers nothing.
        let (Some(target), Some((_, _, hit_damage))) = (target, damage) else {
            continue;
        };
        let hit = HitContext {
            world_id,
            scene_id,
            world_system: world_system.as_deref(),
            auto_apply: effective_auto_apply,
            now,
        };
        if let Some(offer_id) = settle_hit_pg(
            &mut tx,
            systems_dir,
            user_id,
            &hit,
            part,
            target,
            attack_id,
            &hit_damage,
            &flags,
        )
        .await?
        {
            made.offer_ids.push(offer_id);
        }
    }

    tx.commit().await?;
    Ok(made)
}

/// The scene an attack belongs to, for a caller holding only its id.
pub async fn scene_of_attack_pg(
    conn: &mut sqlx::PgConnection,
    attack_id: Uuid,
) -> Result<Option<(Uuid, Uuid)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT a.world_id, a.scene_id FROM world_attacks a
         JOIN scenes s ON s.scene_id = a.scene_id
         WHERE a.id = $1 LIMIT 1",
        attack_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .map(|row| (row.world_id, row.scene_id)))
}
