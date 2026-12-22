//! Spec 084 US4 (research R7): a missed attack, rerolled.
//!
//! `rerollRoll` on a `to_hit` roll records the new to-hit as any reroll does,
//! then comes here, on the same transaction. The reroll is the same attack:
//! it is judged against the defence stored with the first one (whatever the
//! target's armour is now), it copies the first row's target, labels,
//! distance, flags and cost into a new row that points back at it, and it
//! spends nothing from the action budget. A hit rolls its damage and offers
//! or applies it through `combat::attack_hit`, exactly as a first-time hit.

use rand::Rng;
use thunderforge_combat::attack::judge;
use thunderforge_combat::reach::is_melee;
use thunderforge_dice::PlaceholderBindings;
use uuid::Uuid;

use crate::combat::attack::FightRefusal;
use crate::combat::attack_hit::{DamageShape, HitContext, roll_hit_damage_pg, settle_hit_pg};
use crate::combat::records::*;
use crate::combat::weapon::Part;
use crate::models::RollRecord;
use crate::rolls::facets::RollMeta;
use crate::rolls::reroll::{A_HIT, NOT_A_D20_TEST};
use crate::world_events::EVENT_CODE_ATTACK_MADE;

/// What a rerolled attack wrote.
#[derive(Clone, Debug)]
pub struct RerolledAttack {
    pub attack_id: Uuid,
    pub outcome: String,
    pub offer_id: Option<Uuid>,
}

/// Re-judge the attack `old_roll_id` was the to-hit of, with `new_roll` as
/// its to-hit. Refused for a hit, and for a to-hit no attack was made with.
///
/// On the caller's transaction.
pub(crate) async fn reroll_attack_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    old_roll_id: Uuid,
    new_roll: &RollRecord,
    rng: &mut R,
) -> Result<RerolledAttack, FightRefusal> {
    let first = sqlx::query_as!(
        AttackRecord,
        r#"SELECT id, world_id, scene_id, combat_id, attacker_token_id, target_token_id,
                  attacker_label, target_label, ability_id, item_id, ability_name,
                  multiattack_of, to_hit_roll_id, damage_roll_id, defence, outcome, distance,
                  flags AS "flags: Vec<Option<String>>", action_cost, created_by, updated_by,
                  created_at, updated_at, attacker_kind, reroll_of
           FROM world_attacks WHERE to_hit_roll_id = $1 LIMIT 1 FOR UPDATE"#,
        old_roll_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| FightRefusal::Invalid(NOT_A_D20_TEST.to_string()))?;
    if crate::rules::attack::is_hit(&first.outcome) {
        return Err(FightRefusal::Invalid(A_HIT.to_string()));
    }
    let world_id = first.world_id;
    let target = first.target_token_id;
    let outcome = judge(target.is_some(), first.defence, new_roll.result_value);

    let bindings: PlaceholderBindings = new_roll
        .bindings
        .clone()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    let part = if outcome == OUTCOME_HIT {
        Some(part_of_pg(&mut *conn, &first).await?)
    } else {
        None
    };
    let world = sqlx::query!(
        "SELECT game_system_id, auto_apply_npc_damage FROM worlds WHERE id = $1 LIMIT 1",
        world_id
    )
    .fetch_one(&mut *conn)
    .await?;
    let (world_system, world_auto_apply) = (world.game_system_id, world.auto_apply_npc_damage);
    // Spec 084 R6: the reroll's damage is shaped as the first hit's would
    // have been, in melee when the stored distance is within the reach.
    let damage = match &part {
        Some(part) => {
            let trait_data = match new_roll.actor_id {
                Some(actor_id) => crate::rolls::facets::sheet_of_pg(&mut *conn, actor_id).await?,
                None => serde_json::Value::Null,
            };
            let shape = DamageShape {
                system_id: world_system.as_deref().unwrap_or_default(),
                trait_data: &trait_data,
                melee: is_melee(first.distance, &part.reach),
                // A reroll is judged hit or miss only (spec 126 leaves its
                // critical to the original attack).
                critical: None,
            };
            let meta = RollMeta {
                actor_id: new_roll.actor_id,
                ..RollMeta::default()
            };
            roll_hit_damage_pg(
                &mut *conn, world_id, user_id, part, &bindings, shape, meta, rng,
            )
            .await?
        }
        None => None,
    };

    let now = chrono::Utc::now().naive_utc();
    let attack_id = Uuid::now_v7();
    insert_attack_pg(
        &mut *conn,
        &AttackRecord {
            id: attack_id,
            to_hit_roll_id: Some(new_roll.id),
            damage_roll_id: damage.as_ref().map(|(id, _, _)| *id),
            outcome: outcome.to_string(),
            created_by: user_id,
            updated_by: user_id,
            created_at: now,
            updated_at: now,
            reroll_of: Some(first.id),
            ..first.clone()
        },
    )
    .await?;
    let _ = crate::world_events::record_world_event_pg(
        &mut *conn,
        world_id,
        EVENT_CODE_ATTACK_MADE,
        Some(serde_json::json!({ "attackId": attack_id })),
        user_id,
    )
    .await;

    let mut rerolled = RerolledAttack {
        attack_id,
        outcome: outcome.to_string(),
        offer_id: None,
    };
    let (Some(target), Some(part), Some((_, _, hit_damage))) = (target, part, damage) else {
        return Ok(rerolled);
    };
    let auto_apply = crate::combat::turn::running_combat_pg(&mut *conn, world_id, first.scene_id)
        .await?
        .and_then(|(_, override_)| override_)
        .unwrap_or(world_auto_apply);
    let flags: Vec<String> = first.flags.iter().flatten().cloned().collect();
    rerolled.offer_id = settle_hit_pg(
        conn,
        systems_dir,
        user_id,
        &HitContext {
            world_id,
            scene_id: first.scene_id,
            world_system: world_system.as_deref(),
            auto_apply,
            now,
        },
        &part,
        target,
        attack_id,
        &hit_damage,
        &flags,
    )
    .await?;
    Ok(rerolled)
}

/// The part the first attack was made with, as it is declared now. The
/// attack was allowed when it was made, so whoever runs the world's view of
/// the weapon is the one rebuilt: a multiattack's part need not be on the
/// attacker's own sheet.
async fn part_of_pg(
    conn: &mut sqlx::PgConnection,
    first: &AttackRecord,
) -> Result<Part, FightRefusal> {
    let weapon = crate::combat::weapon::find_weapon_pg(
        &mut *conn,
        first.world_id,
        None,
        true,
        first
            .item_id
            .is_none()
            .then_some(first.ability_id)
            .flatten(),
        first.item_id,
    )
    .await?;
    // The attacker's own numbers, as the attack was made with (spec 122).
    let actor_id = match first.attacker_token_id {
        Some(token) => sqlx::query_scalar!(
            "SELECT actor_id FROM tokens WHERE token_id = $1 LIMIT 1",
            token,
        )
        .fetch_optional(&mut *conn)
        .await?
        .flatten(),
        None => None,
    };
    let mut parts =
        crate::combat::weapon::parts_of_pg(conn, first.world_id, actor_id, &weapon).await?;
    if parts.is_empty() {
        return Err(FightRefusal::NotFound(
            "That creature has no such attack".to_string(),
        ));
    }
    let at = parts
        .iter()
        .position(|part| part.name == first.ability_name)
        .unwrap_or(0);
    Ok(parts.swap_remove(at))
}

#[cfg(test)]
#[path = "attack_reroll_tests.rs"]
mod tests;
