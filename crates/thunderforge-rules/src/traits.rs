//! Spec 126 (US3, R10): damage adjusted by a creature's damage traits.
//!
//! Each typed part of the damage is adjusted on its own: an immunity takes
//! it to nothing; otherwise the steps the system declares run in its order
//! (5e: half on a successful save, then resistance, then vulnerability),
//! each rounding as declared. A creature's traits are read from the fields
//! `combat.damageTraits` names; its conditions add their own (`resistAll`,
//! `immuneTypes`). Untyped damage is left as rolled, and says so.
//!
//! Every adjustment carries a reason code the table reads:
//! `immune:<type>`, `resistant:<type>`, `resistant_all:<condition>`,
//! `vulnerable:<type>`, `half_on_success`, `untyped`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::conditions::EffectiveConditions;
use crate::manifest::{DamageTraitsRule, Rounding, TraitStep, read_field_path};

/// One typed part of a damage roll, as rolled.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DamagePart {
    /// A damage type the system declares; `None` for untyped damage.
    #[serde(default)]
    pub damage_type: Option<String>,
    pub rolled: i32,
}

/// A part after the target's traits: what it rolled, what it does, and why.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdjustedPart {
    #[serde(default)]
    pub damage_type: Option<String>,
    pub rolled: i32,
    pub applied: i32,
    #[serde(default)]
    pub reasons: Vec<String>,
}

/// A creature's damage traits, as its sheet records them (lowercased).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Traits {
    pub resistances: Vec<String>,
    pub vulnerabilities: Vec<String>,
    pub immunities: Vec<String>,
}

impl Traits {
    /// The traits at the fields `rule` names in `sheet` (an object keyed by
    /// slot, `trait_data` and the like). A field holds a list of type ids,
    /// or one id; anything else is nothing.
    pub fn from_sheet(sheet: &Value, rule: &DamageTraitsRule) -> Self {
        Self {
            resistances: ids_at(sheet, &rule.resistances),
            vulnerabilities: ids_at(sheet, &rule.vulnerabilities),
            immunities: ids_at(sheet, &rule.immunities),
        }
    }

    /// Whether the creature has any trait at all.
    pub fn any(&self) -> bool {
        !(self.resistances.is_empty()
            && self.vulnerabilities.is_empty()
            && self.immunities.is_empty())
    }
}

/// The ids at `path` in `sheet`, trimmed and lowercased.
pub fn ids_at(sheet: &Value, path: &str) -> Vec<String> {
    let clean = |s: &str| {
        let s = s.trim().to_lowercase();
        (!s.is_empty()).then_some(s)
    };
    match read_field_path(sheet, path) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .filter_map(clean)
            .collect(),
        Some(Value::String(one)) => clean(one).into_iter().collect(),
        _ => Vec::new(),
    }
}

fn halve(amount: i32, rounding: Rounding) -> i32 {
    match rounding {
        Rounding::Down => amount.div_euclid(2),
        Rounding::Up => amount - amount.div_euclid(2),
    }
}

/// Each part adjusted by `traits` and `conditions` under `rule`;
/// `half_on_success` when a successful save halves the damage.
pub fn adjust(
    parts: &[DamagePart],
    traits: &Traits,
    conditions: &EffectiveConditions,
    rule: &DamageTraitsRule,
    half_on_success: bool,
) -> Vec<AdjustedPart> {
    // What the creature's conditions give: resistance to everything, by
    // whom, and immunity to types.
    let mut resist_all: Option<String> = None;
    let mut condition_immune: Vec<String> = Vec::new();
    for id in conditions.held.keys() {
        let Some(damage) = conditions
            .rules_of(id)
            .and_then(|r| r.effects.as_ref())
            .and_then(|e| e.damage.as_ref())
        else {
            continue;
        };
        if damage.resist_all && resist_all.is_none() {
            resist_all = Some(id.clone());
        }
        condition_immune.extend(damage.immune_types.iter().map(|t| t.to_lowercase()));
    }
    let order: Vec<TraitStep> = if rule.order.is_empty() {
        vec![
            TraitStep::HalfOnSuccess,
            TraitStep::Resistance,
            TraitStep::Vulnerability,
        ]
    } else {
        rule.order.clone()
    };

    parts
        .iter()
        .map(|part| {
            let kind = part.damage_type.as_deref().map(str::to_lowercase);
            let mut reasons = Vec::new();
            let mut amount = part.rolled.max(0);
            if let Some(kind) = kind.as_deref()
                && (traits.immunities.iter().any(|t| t == kind)
                    || condition_immune.iter().any(|t| t == kind))
            {
                return AdjustedPart {
                    damage_type: part.damage_type.clone(),
                    rolled: part.rolled,
                    applied: 0,
                    reasons: vec![format!("immune:{kind}")],
                };
            }
            for step in &order {
                match step {
                    TraitStep::HalfOnSuccess if half_on_success => {
                        amount = halve(amount, rule.rounding);
                        reasons.push("half_on_success".to_string());
                    }
                    TraitStep::Resistance => {
                        if let Some(kind) = kind.as_deref()
                            && traits.resistances.iter().any(|t| t == kind)
                        {
                            amount = halve(amount, rule.rounding);
                            reasons.push(format!("resistant:{kind}"));
                        } else if let Some(by) = &resist_all {
                            amount = halve(amount, rule.rounding);
                            reasons.push(format!("resistant_all:{by}"));
                        }
                    }
                    TraitStep::Vulnerability => {
                        if let Some(kind) = kind.as_deref()
                            && traits.vulnerabilities.iter().any(|t| t == kind)
                        {
                            amount = amount.saturating_mul(2);
                            reasons.push(format!("vulnerable:{kind}"));
                        }
                    }
                    TraitStep::HalfOnSuccess => {}
                }
            }
            if kind.is_none() && resist_all.is_none() {
                reasons.push("untyped".to_string());
            }
            AdjustedPart {
                damage_type: part.damage_type.clone(),
                rolled: part.rolled,
                applied: amount,
                reasons,
            }
        })
        .collect()
}

/// What the parts do together.
pub fn total(parts: &[AdjustedPart]) -> i32 {
    parts.iter().map(|p| p.applied).fold(0, i32::saturating_add)
}

/// What the parts rolled together.
pub fn rolled(parts: &[AdjustedPart]) -> i32 {
    parts.iter().map(|p| p.rolled).fold(0, i32::saturating_add)
}

#[cfg(test)]
#[path = "traits_tests.rs"]
mod tests;
