//! What a hit does after it is judged (spec 046 steps 7 and 8, research R7 of
//! spec 084): roll the damage, then offer it to whoever controls the target,
//! or apply it when auto-apply holds.
//!
//! `record_attack` and the reroll of a missed attack (`combat::attack_reroll`)
//! both settle a hit here, so a hit that a reroll makes deals its damage
//! exactly as a first-time hit does.
//!
//! The damage is rolled before the attack row is written, because the row
//! names the damage roll; the offer comes after, because it names the row.
//! So this is two calls, in that order, with the row inserted between them.

use rand::Rng;
use thunderforge_canvas_core::roll_facets::{Advantage, RollKind, ShapeInput};
use thunderforge_combat::attack::{damage_source, offered_amount};
use thunderforge_dice::{PlaceholderBindings, RollResolution};
use uuid::Uuid;

use crate::combat::attack::{FightRefusal, auto_apply_holds};
use crate::combat::hit_points::HitPointChangeKind;
use crate::combat::manifest::combat_for_system;
use crate::combat::records::*;
use crate::combat::weapon::Part;
use crate::rolls::facets::{RollMeta, shape_roll};
use crate::world_events::EVENT_CODE_OFFER_CHANGED;

/// Where a hit lands and what the table has said about applying damage.
pub(crate) struct HitContext<'a> {
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub world_system: Option<&'a str>,
    /// The encounter's auto-apply override, else the world's setting.
    pub auto_apply: bool,
    pub now: chrono::NaiveDateTime,
}

/// What shapes a hit's damage (spec 084 research R6): the world's system,
/// the attacker's sheet, and whether the attack was made in melee.
pub(crate) struct DamageShape<'a> {
    pub system_id: &'a str,
    pub trait_data: &'a serde_json::Value,
    pub melee: bool,
    /// Spec 126 (O1): a critical hit's damage, in the world's mode.
    pub critical: Option<thunderforge_combat::critical::CriticalDamage>,
}

/// What a hit's damage roll came to: its total, and the same split into the
/// part's typed formulas (spec 126 US3).
#[derive(Debug, Clone)]
pub(crate) struct HitDamage {
    pub total: f64,
    pub parts: Vec<thunderforge_rules::traits::DamagePart>,
}

/// A hit's damage roll, shaped by the attacker's pack and recorded like any
/// roll as `damage`, or `None` when the part has nothing to roll.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn roll_hit_damage_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    user_id: Uuid,
    part: &Part,
    bindings: &PlaceholderBindings,
    shape: DamageShape<'_>,
    mut meta: RollMeta,
    rng: &mut R,
) -> Result<Option<(Uuid, RollResolution, HitDamage)>, FightRefusal> {
    let Some(source) = damage_source(&part.damage) else {
        return Ok(None);
    };
    // Spec 126: a critical rolls the dice twice, or the whole roll doubled. A
    // formula whose dice count is not a number cannot be rewritten, and is
    // doubled instead; the facet says which.
    use thunderforge_combat::critical::{self, CriticalDamage};
    let critical =
        shape.critical.map(
            |mode| match critical::critical_damage_formula(&source, mode) {
                Ok(formula) => (formula, mode),
                Err(_) => (source.clone(), CriticalDamage::DoubleTotal),
            },
        );
    let source = critical
        .as_ref()
        .map_or_else(|| source.clone(), |(formula, _)| formula.clone());
    let shaped = shape_roll(
        shape.system_id,
        ShapeInput {
            kind: RollKind::Damage,
            formula: &source,
            trait_data: shape.trait_data,
            advantage: Advantage::Normal,
            melee: shape.melee,
            item_properties: &part.properties,
        },
    )
    .map_err(FightRefusal::Invalid)?;
    meta.roll_kind = Some(RollKind::Damage);
    meta.facets = shaped.facets;
    if let Some((_, mode)) = critical {
        meta.facets.push(critical::critical_damage_facet(mode));
    }
    let doubled = critical.map(|(_, mode)| mode);
    // Each formula as it was rolled within the whole, for the split.
    let per_part: Vec<String> =
        part.damage
            .iter()
            .map(|formula| match doubled {
                Some(mode) => critical::critical_damage_formula(formula, mode)
                    .unwrap_or_else(|_| formula.clone()),
                None => formula.clone(),
            })
            .collect();
    crate::combat::attack::roll_and_record_pg(
        conn,
        world_id,
        user_id,
        &shaped.formula,
        &format!("{} damage", part.name),
        bindings,
        meta,
        rng,
    )
    .await
    .map(|(id, resolution, value)| {
        let total = doubled.map_or(value, |mode| critical::critical_total(mode, value));
        let split = thunderforge_combat::attack::split_damage(&per_part, &resolution, bindings)
            .map(|values| {
                values
                    .into_iter()
                    .map(|v| doubled.map_or(v, |mode| critical::critical_total(mode, v)))
                    .collect()
            });
        let parts = crate::combat::traits::typed_parts(&part.damage_types, split, total);
        Some((id, resolution, HitDamage { total, parts }))
    })
}

/// The damage a hit rolled, offered to whoever controls `target` (C5), or
/// applied when auto-apply holds, and event 30. `None` when the target's
/// pack declares no hit points (M1): the number is shown and nothing offered.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn settle_hit_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    hit: &HitContext<'_>,
    part: &Part,
    target: Uuid,
    attack_id: Uuid,
    damage: &HitDamage,
    flags: &[String],
) -> Result<Option<Uuid>, FightRefusal> {
    use sqlx::Connection as _;

    let HitContext {
        world_id,
        scene_id,
        world_system,
        auto_apply,
        now,
    } = *hit;
    let target_system = target_system_pg(&mut *conn, world_system, target).await?;
    // M1: a pack with no hit points shows the number and offers nothing.
    let declares_hit_points = target_system
        .as_deref()
        .is_some_and(|id| combat_for_system(systems_dir, id).hit_points.is_some());
    if !declares_hit_points {
        return Ok(None);
    }

    let target_control = crate::combat::controllers::token_control_pg(&mut *conn, target)
        .await?
        .ok_or_else(|| FightRefusal::NotFound("That target is not on this scene".to_string()))?;
    let target_linked = sqlx::query_scalar!(
        "SELECT linked FROM tokens WHERE token_id = $1 LIMIT 1",
        target
    )
    .fetch_one(&mut *conn)
    .await?;
    // Spec 126 US3: each typed part after the target's traits.
    let rule = target_system
        .as_deref()
        .and_then(|id| combat_for_system(systems_dir, id).damage_traits.clone());
    let adjusted = if rule.is_some() {
        let (sheet, in_force) =
            crate::combat::traits::target_pg(&mut *conn, systems_dir, target).await?;
        crate::combat::traits::adjust_damage(&damage.parts, rule.as_ref(), &sheet, &in_force, false)
    } else {
        crate::combat::traits::AdjustedDamage {
            rolled: offered_amount(damage.total),
            amount: offered_amount(damage.total),
            parts: None,
        }
    };
    let amount = adjusted.amount;
    let offer_id = Uuid::now_v7();
    insert_offer_pg(
        &mut *conn,
        &OfferRecord {
            id: offer_id,
            world_id,
            scene_id,
            attack_id: Some(attack_id),
            target_token_id: target,
            target_linked,
            kind: OFFER_DAMAGE.to_string(),
            amount,
            status: OFFER_PENDING.to_string(),
            resolved_by: None,
            resolved_on_behalf: false,
            resolved_at: None,
            created_by: user_id,
            updated_by: user_id,
            created_at: now,
            updated_at: now,
            rolled_amount: adjusted.parts.as_ref().map(|_| adjusted.rolled),
            parts: adjusted.parts.clone(),
            save_id: None,
            effect_id: None,
            condition_id: None,
            level: None,
        },
    )
    .await?;

    // C5: auto-apply, or the offer waits for whoever controls the target.
    let players =
        crate::combat::controllers::player_controllers_pg(&mut *conn, &target_control).await?;
    if auto_apply_holds(auto_apply, &players, flags, part.reach.needs_line_of_sight) {
        // A savepoint: a creature with no hit points recorded leaves the
        // offer pending for a person to deal with, rather than losing the
        // attack.
        let mut savepoint = conn.begin().await?;
        let applied: Result<(), FightRefusal> = async {
            crate::combat::hit_points::apply_hit_point_change_pg(
                &mut savepoint,
                systems_dir,
                target,
                HitPointChangeKind::Damage,
                amount,
                user_id,
            )
            .await
            .map_err(FightRefusal::Invalid)?;
            // Spec 126 R9: damage tests a concentrating creature.
            let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::from_rng(&mut rand::rng());
            crate::combat::effects::after_damage_pg(
                &mut savepoint,
                systems_dir,
                target,
                amount,
                user_id,
                &mut rng,
            )
            .await?;
            sqlx::query!(
                "UPDATE world_offers SET status = $2, resolved_at = $3 WHERE id = $1",
                offer_id,
                OFFER_APPLIED,
                Some(now),
            )
            .execute(&mut *savepoint)
            .await?;
            Ok(())
        }
        .await;
        match applied {
            Ok(()) => savepoint.commit().await?,
            Err(refusal) => {
                savepoint.rollback().await?;
                if let FightRefusal::Invalid(reason) = &refusal {
                    tracing::info!(offer_id = %offer_id, %reason, "auto-apply left an offer pending");
                } else {
                    return Err(refusal);
                }
            }
        }
    }
    let _ = crate::world_events::record_world_event_pg(
        &mut *conn,
        world_id,
        EVENT_CODE_OFFER_CHANGED,
        Some(serde_json::json!({ "offerId": offer_id })),
        user_id,
    )
    .await;
    Ok(Some(offer_id))
}

/// The system a target's hit points are declared by: its actor's, else the
/// world's — the same resolution `apply_hit_point_change` makes.
async fn target_system_pg(
    conn: &mut sqlx::PgConnection,
    world_system: Option<&str>,
    target: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    let actor_system = sqlx::query_scalar!(
        "SELECT a.game_system_id FROM tokens t JOIN world_actors a ON a.id = t.actor_id
         WHERE t.token_id = $1 LIMIT 1",
        target
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten();
    Ok(actor_system.or_else(|| world_system.map(str::to_string)))
}

/// Whether `target`'s system declares hit points (M1): a pack without them
/// shows the number and offers nothing. Spec 126's saves ask too.
pub(crate) async fn declares_hit_points_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_system: Option<&str>,
    target: Uuid,
) -> Result<bool, FightRefusal> {
    let target_system = target_system_pg(&mut *conn, world_system, target).await?;
    Ok(target_system
        .as_deref()
        .is_some_and(|id| combat_for_system(systems_dir, id).hit_points.is_some()))
}
