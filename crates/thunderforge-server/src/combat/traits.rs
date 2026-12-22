//! Spec 126 US3 (R10, FR-019–FR-021): a damage offer adjusted per typed part
//! by the target's damage traits and conditions.
//!
//! A hit and a save both come here with the damage they rolled, split into
//! typed parts. The target's traits are read from the fields its system's
//! `combat.damageTraits` names, on its actor's sheet; its conditions add
//! theirs. A system that declares no damage traits keeps the old arithmetic
//! (half on a successful save, nothing else) and stores no parts.

use serde_json::Value;
use thunderforge_combat::attack::offered_amount;
use thunderforge_rules::conditions::EffectiveConditions;
use thunderforge_rules::manifest::DamageTraitsRule;
use thunderforge_rules::traits::{self, DamagePart, Traits};
use uuid::Uuid;

/// What an offer of damage carries after the target's traits.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AdjustedDamage {
    pub rolled: i32,
    pub amount: i32,
    /// `[{ damageType, rolled, applied, reasons }]`; `None` when the
    /// system declares no damage traits.
    pub parts: Option<Value>,
}

/// The rolled damage as typed parts: one per formula when the roll could
/// be split (`split`), else the whole roll as one part, typed when every
/// formula is the same type.
pub(crate) fn typed_parts(
    types: &[Option<String>],
    split: Option<Vec<f64>>,
    total: f64,
) -> Vec<DamagePart> {
    match split {
        Some(values) if values.len() == types.len() && !values.is_empty() => types
            .iter()
            .zip(values)
            .map(|(kind, value)| DamagePart {
                damage_type: kind.clone(),
                rolled: offered_amount(value),
            })
            .collect(),
        _ => {
            let one_type = types
                .first()
                .cloned()
                .flatten()
                .filter(|first| types.iter().all(|t| t.as_deref() == Some(first)));
            vec![DamagePart {
                damage_type: one_type,
                rolled: offered_amount(total),
            }]
        }
    }
}

/// `parts` after the target's `sheet` and conditions, under `rule`;
/// `half` when a successful save halves it.
pub(crate) fn adjust_damage(
    parts: &[DamagePart],
    rule: Option<&DamageTraitsRule>,
    sheet: &Value,
    in_force: &EffectiveConditions,
    half: bool,
) -> AdjustedDamage {
    let rolled = parts.iter().map(|p| p.rolled).fold(0, i32::saturating_add);
    let Some(rule) = rule else {
        return AdjustedDamage {
            rolled,
            amount: if half { rolled / 2 } else { rolled },
            parts: None,
        };
    };
    let adjusted = traits::adjust(
        parts,
        &Traits::from_sheet(sheet, rule),
        in_force,
        rule,
        half,
    );
    AdjustedDamage {
        rolled,
        amount: traits::total(&adjusted),
        parts: serde_json::to_value(&adjusted).ok(),
    }
}

/// A target token's sheet (an object keyed by slot) and its conditions:
/// its actor's, or nothing for a token with none.
pub(crate) async fn target_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    token: Uuid,
) -> Result<(Value, EffectiveConditions), sqlx::Error> {
    let actor = sqlx::query_scalar!("SELECT actor_id FROM tokens WHERE token_id = $1", token)
        .fetch_optional(&mut *conn)
        .await?
        .flatten();
    let Some(actor) = actor else {
        return Ok((Value::Null, EffectiveConditions::default()));
    };
    let (sheet, _) = crate::combat::save::sheet_value_pg(&mut *conn, actor).await?;
    let in_force =
        crate::actor_conditions::effective_by_actors_pg(&mut *conn, systems_dir, &[actor])
            .await?
            .remove(&actor)
            .unwrap_or_default();
    Ok((sheet, in_force))
}

/// The typed parts a save's action rolled, as its row keeps them.
pub(crate) async fn save_parts_pg(
    conn: &mut sqlx::PgConnection,
    save_id: Uuid,
) -> Result<Option<Vec<DamagePart>>, sqlx::Error> {
    Ok(sqlx::query_scalar!(
        "SELECT damage_parts FROM world_saves WHERE id = $1",
        save_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten()
    .and_then(|value| serde_json::from_value(value).ok()))
}

/// Keeps `parts` on a save's row.
pub(crate) async fn keep_save_parts_pg(
    conn: &mut sqlx::PgConnection,
    save_id: Uuid,
    parts: &[DamagePart],
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE world_saves SET damage_parts = $2 WHERE id = $1",
        save_id,
        serde_json::to_value(parts).ok(),
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}
