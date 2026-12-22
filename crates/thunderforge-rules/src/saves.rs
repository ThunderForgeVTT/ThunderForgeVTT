//! Saving throws (spec 126 R6, R8, R9): a save's DC, where its modifier
//! comes from, what the creature's conditions and standing modifiers do to
//! it, how it is judged, what it leads to, and concentration's DC.
//!
//! Pure: the server reads the sheets and conditions, rolls, and records;
//! this decides. Nothing here names a system's abilities or conditions:
//! every id is one the same manifest declares.

use serde_json::Value;

use crate::block::{DamageOutcome, DcFrom, DcRule, SaveDecl};
use crate::conditions::{self, Distance, EffectiveConditions, RollInput, RollModification};
use crate::manifest::{CombatSaves, ConcentrationDc, RollEffectKind, read_field_path};

/// The check group a save is rolled in, so a condition's `checkGroups`
/// reaches it as it reaches a save rolled from the sheet.
pub const SAVE_GROUP: &str = "saves";

/// A save's DC: a fixed number, or the caster's declared DC field. `None`
/// when the caster has no such value (the server refuses the call).
pub fn dc(rule: &DcRule, saves: &CombatSaves, caster: Option<&Value>) -> Option<i32> {
    match rule {
        DcRule::Fixed { fixed } => Some(*fixed),
        DcRule::From {
            from: DcFrom::Caster,
        } => caster
            .and_then(|data| read_field_path(data, &saves.dc_from))
            .and_then(Value::as_i64)
            .map(|v| v.clamp(i32::MIN as i64, i32::MAX as i64) as i32),
    }
}

/// Where a save's modifier comes from (R6.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModifierSource {
    /// The system's declared save check for the ability, with the value the
    /// creature has for it.
    Check { check_id: String, value: i32 },
    /// No check value: the ability's modifier.
    Ability(i32),
    /// Neither: a Game Master is asked (edge case).
    NeedsModifier,
}

/// The modifier for a save of `ability`: the declared check when the
/// creature has a value for it, else the ability modifier, else nothing.
pub fn modifier_source(
    saves: &CombatSaves,
    ability: &str,
    check_value: Option<i32>,
    ability_modifier: Option<i32>,
) -> ModifierSource {
    match (saves.checks.get(ability), check_value) {
        (Some(check_id), Some(value)) => ModifierSource::Check {
            check_id: check_id.clone(),
            value,
        },
        _ => match ability_modifier {
            Some(modifier) => ModifierSource::Ability(modifier),
            None => ModifierSource::NeedsModifier,
        },
    }
}

/// What the target's conditions do to a save of `ability` (R3): the same
/// evaluator a check uses, on the declared save check in the saves group.
pub fn condition_effects(
    saves: &CombatSaves,
    ability: &str,
    target: &EffectiveConditions,
) -> RollModification {
    let check_id = saves.checks.get(ability).map(String::as_str);
    conditions::modify(&RollInput {
        kind: RollEffectKind::Check,
        check_id,
        check_group: Some(SAVE_GROUP),
        roller: Some(target),
        target: None,
        distance: Distance::Unknown,
        source_in_sight: None,
    })
}

/// A creature's standing save modifiers for one ability (R6.2, US2-6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standing {
    pub advantage: bool,
    pub disadvantage: bool,
    pub bonus: i32,
    /// Fixed codes: `standing:advantage`, `standing:disadvantage`,
    /// `standing:bonus:<n>`.
    pub reasons: Vec<String>,
    /// Modifiers that hold only under a condition the engine cannot judge
    /// ("against spells"): shown, never applied (FR-031).
    pub reminders: Vec<String>,
}

/// The standing modifiers in the field `combat.saves.modifiersFrom` names:
/// `[{ mode: advantage|disadvantage|bonus, ability: <id>|all, amount?,
/// condition? }]`. Anything else in the list is skipped.
pub fn standing_modifiers(list: Option<&Value>, ability: &str) -> Standing {
    let mut out = Standing::default();
    let Some(items) = list.and_then(Value::as_array) else {
        return out;
    };
    for item in items {
        let Some(applies_to) = item.get("ability").and_then(Value::as_str) else {
            continue;
        };
        if applies_to != "all" && applies_to != ability {
            continue;
        }
        let Some(mode) = item.get("mode").and_then(Value::as_str) else {
            continue;
        };
        let amount = item.get("amount").and_then(Value::as_i64).unwrap_or(0) as i32;
        let condition = item
            .get("condition")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if !condition.is_empty() {
            let what = match mode {
                "bonus" => format!("{amount:+}"),
                other => other.to_string(),
            };
            out.reminders.push(format!("{what} {condition}"));
            continue;
        }
        match mode {
            "advantage" => {
                out.advantage = true;
                out.reasons.push("standing:advantage".into());
            }
            "disadvantage" => {
                out.disadvantage = true;
                out.reasons.push("standing:disadvantage".into());
            }
            "bonus" if amount != 0 => {
                out.bonus += amount;
                out.reasons.push(format!("standing:bonus:{amount}"));
            }
            _ => {}
        }
    }
    out
}

/// A save's result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveResult {
    Success,
    Failure,
}

impl SaveResult {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
        }
    }
}

/// Meeting the DC succeeds; an automatic failure fails whatever the total.
pub fn judge_save(total: i32, dc: i32, auto_fail: bool) -> SaveResult {
    if !auto_fail && total >= dc {
        SaveResult::Success
    } else {
        SaveResult::Failure
    }
}

/// What a save leads to for one target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveOutcome {
    pub damage: DamageOutcome,
    /// The conditions to offer, less those the target is immune to.
    pub conditions: Vec<String>,
    /// `immune_condition:<id>` for each dropped.
    pub reasons: Vec<String>,
    /// The part left to the table.
    pub ruling: Option<String>,
}

/// The declared outcome for `result`, with the conditions the target is
/// immune to dropped and said.
pub fn outcome(decl: &SaveDecl, result: SaveResult, immune: &[String]) -> SaveOutcome {
    let declared = match result {
        SaveResult::Success => &decl.on_success,
        SaveResult::Failure => &decl.on_fail,
    };
    let mut out = SaveOutcome {
        damage: declared.damage,
        conditions: Vec::new(),
        reasons: Vec::new(),
        ruling: declared.ruling.clone(),
    };
    for id in &declared.conditions {
        if immune.contains(id) {
            out.reasons.push(format!("immune_condition:{id}"));
        } else {
            out.conditions.push(id.clone());
        }
    }
    out
}

/// The conditions a creature cannot be given: its declared condition
/// immunities (the field `combat.damageTraits.conditionImmunities` names)
/// plus any its conditions grant (`damage.immuneConditions`).
pub fn condition_immunities(field: Option<&Value>, held: &EffectiveConditions) -> Vec<String> {
    let mut out: Vec<String> = field
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    for id in held.held.keys() {
        let granted = held
            .rules_of(id)
            .and_then(|r| r.effects.as_ref())
            .and_then(|e| e.damage.as_ref())
            .map(|d| d.immune_conditions.clone())
            .unwrap_or_default();
        for condition in granted {
            if !out.contains(&condition) {
                out.push(condition);
            }
        }
    }
    out
}

/// Concentration's DC for `damage` taken: the base, or half the damage
/// (rounded down) when that is higher, never above the maximum.
pub fn concentration_dc(rule: &ConcentrationDc, damage: i32) -> i32 {
    let half = if rule.half_damage {
        damage.max(0) / 2
    } else {
        0
    };
    let dc = rule.base.max(half);
    match rule.max {
        Some(max) => dc.min(max),
        None => dc,
    }
}

#[cfg(test)]
#[path = "saves_tests.rs"]
mod tests;
