//! A piece's attack, written onto the world's row when it is adopted (spec
//! 048 T064).
//!
//! The 5e hook puts an attack row on the piece as spec 046 holds an attack:
//! `fields.attack.effects` (the printed to-hit as `ATTACK_ROLL`, the damage
//! as `DAMAGE`) and its reach and ranges. The world's item or ability is
//! what the attack flow reads, so without these an adopted longsword has
//! nothing to roll.

use serde_json::Value;
use uuid::Uuid;

/// The effect kinds the attack flow and the compendium know, as stored.
fn effect_type(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "attack_roll" => Some("attack_roll"),
        "damage" => Some("damage"),
        "heal" => Some("heal"),
        "modifier" => Some("modifier"),
        _ => None,
    }
}

fn distance(attack: &Value, key: &str) -> Option<f64> {
    attack
        .get(key)
        .and_then(Value::as_f64)
        .filter(|feet| feet.is_finite() && *feet >= 0.0)
}

/// The (kind, formula) pairs the piece names, in order, skipping any the
/// world could not roll.
fn effects(attack: &Value) -> Vec<(&'static str, String)> {
    attack
        .get("effects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|effect| {
            let kind = effect_type(effect.get("effect_type")?.as_str()?)?;
            let formula = effect.get("formula")?.as_str()?.trim();
            (!formula.is_empty() && formula.len() <= 200).then(|| (kind, formula.to_string()))
        })
        .take(16)
        .collect()
}

/// Write `fields.attack`, when the piece has one, onto the world's row.
pub async fn write(
    conn: &mut sqlx::PgConnection,
    fields: &Value,
    ability_id: Option<Uuid>,
    item_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let Some(attack) = fields.get("attack").filter(|a| a.is_object()) else {
        return Ok(());
    };
    let (reach, normal, long) = (
        distance(attack, "reach"),
        distance(attack, "range_normal"),
        distance(attack, "range_long"),
    );
    let effects = effects(attack);
    // Spec 126 T045: a printed save the piece carries as rules (R8).
    let rules = attack.get("rules").filter(|r| r.is_object()).cloned();
    if let Some(rules) = &rules {
        if let Some(id) = item_id {
            sqlx::query!("UPDATE world_items SET rules = $2 WHERE id = $1", id, rules)
                .execute(&mut *conn)
                .await?;
        } else if let Some(id) = ability_id {
            sqlx::query!(
                "UPDATE world_abilities SET rules = $2 WHERE id = $1",
                id,
                rules
            )
            .execute(&mut *conn)
            .await?;
        }
    }
    if let Some(id) = item_id {
        sqlx::query!(
            "UPDATE world_items SET reach = $2, range_normal = $3, range_long = $4 WHERE id = $1",
            id,
            reach,
            normal,
            long,
        )
        .execute(&mut *conn)
        .await?;
        for (order, (kind, formula)) in effects.into_iter().enumerate() {
            sqlx::query!(
                "INSERT INTO world_item_effects (id, item_id, effect_type, formula, target,
                     sort_order)
                 VALUES ($1, $2, $3, $4, 'one creature', $5)",
                Uuid::now_v7(),
                id,
                kind,
                formula,
                order as i32,
            )
            .execute(&mut *conn)
            .await?;
        }
    } else if let Some(id) = ability_id {
        sqlx::query!(
            "UPDATE world_abilities SET reach = $2, range_normal = $3, range_long = $4
             WHERE id = $1",
            id,
            reach,
            normal,
            long,
        )
        .execute(&mut *conn)
        .await?;
        for (order, (kind, formula)) in effects.into_iter().enumerate() {
            sqlx::query!(
                "INSERT INTO world_ability_effects (id, ability_id, effect_type, formula, target,
                     sort_order)
                 VALUES ($1, $2, $3, $4, 'one creature', $5)",
                Uuid::now_v7(),
                id,
                kind,
                formula,
                order as i32,
            )
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(())
}
