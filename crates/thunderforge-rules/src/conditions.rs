//! What the conditions a creature holds do to its rolls, its actions and its
//! speed (spec 126 R1, R3, R4, R5).
//!
//! The server loads a creature's rows (`world_actor_conditions`: a condition,
//! the source that holds it, a level) and the system's declarations, and asks
//! here: which conditions are in force ([`effective`], implied ones derived,
//! never stored), what they do to one roll ([`modify`]), what they forbid
//! ([`restrictions`]) and what speed they leave ([`speed`]). Every change
//! comes with the condition that made it, so a roll can say why (FR-002).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::manifest::{
    AdvantageRule, Apply, ConditionEffects, ConditionLevels, Restriction, RollEffectKind, RollSide,
};

/// One condition as its system declares it: what the rules need.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConditionRules {
    pub id: String,
    pub effects: Option<ConditionEffects>,
    pub levels: Option<ConditionLevels>,
}

/// The conditions a manifest declares, with their effects. Lenient: a
/// condition whose effects do not parse declares none (refusing it is
/// install-time validation's job).
pub fn conditions_from_manifest(manifest: &Value) -> Vec<ConditionRules> {
    manifest
        .get("conditions")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("id")?.as_str()?.to_string();
                    let effects = item
                        .get("effects")
                        .filter(|v| !v.is_null())
                        .and_then(|v| serde_json::from_value(v.clone()).ok());
                    let levels = item
                        .get("levels")
                        .filter(|v| !v.is_null())
                        .and_then(|v| serde_json::from_value(v.clone()).ok());
                    Some(ConditionRules {
                        id,
                        effects,
                        levels,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One stored row: a condition held by a source, with a level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldRow {
    pub condition_id: String,
    /// `manual` or an active effect's id.
    pub source_key: String,
    pub level: Option<u8>,
}

/// A condition in force on a creature.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InForce {
    /// The sources holding it directly, in row order; empty when it holds
    /// only because another condition implies it.
    pub sources: Vec<String>,
    /// The conditions implying it, by id.
    pub implied_by: Vec<String>,
    /// The highest level over its rows, for a levelled condition.
    pub level: Option<u8>,
}

/// Every declared condition in force on one creature, by id, with the
/// system's declarations to read them by.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectiveConditions {
    pub held: BTreeMap<String, InForce>,
    declared: BTreeMap<String, ConditionRules>,
}

impl EffectiveConditions {
    pub fn holds(&self, id: &str) -> bool {
        self.held.contains_key(id)
    }

    /// The ids that hold only by implication (R4: derived, never stored).
    pub fn implied(&self) -> Vec<String> {
        self.held
            .iter()
            .filter(|(_, held)| held.sources.is_empty())
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// The declaration of a condition in force.
    pub fn rules_of(&self, id: &str) -> Option<&ConditionRules> {
        self.declared.get(id)
    }
}

/// The conditions in force, from stored rows: an undeclared row is inert,
/// implied conditions are added (with a guard against cycles), and a level is
/// the highest over the condition's rows, capped at its declared maximum.
pub fn effective(_rows: &[HeldRow], _declared: &[ConditionRules]) -> EffectiveConditions {
    EffectiveConditions::default()
}

/// How far apart attacker and target are, as far as anyone knows (R11).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Distance {
    /// Measured on the board, in the system's units (feet).
    Measured(f64),
    /// No positions; the attacker answered "within reach of the rule?".
    Declared { within: bool },
    /// No positions and no answer: distance-bound effects do not apply.
    Unknown,
}

/// One roll to modify.
#[derive(Debug, Clone)]
pub struct RollInput<'a> {
    pub kind: RollEffectKind,
    /// For a check: its id and group in the manifest's `checks`.
    pub check_id: Option<&'a str>,
    pub check_group: Option<&'a str>,
    /// The creature making the roll.
    pub roller: Option<&'a EffectiveConditions>,
    /// The creature the roll is made against (an attack's target).
    pub target: Option<&'a EffectiveConditions>,
    pub distance: Distance,
    /// Whether the source of a sight-bound condition is in the roller's
    /// sight; `None` when nobody knows, which applies the effect (the
    /// condition was put on to be in force; its ruling text says the rest).
    pub source_in_sight: Option<bool>,
}

/// Why a roll changed: the condition, the effect, and whose side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionReason {
    pub condition: String,
    pub apply: Apply,
    pub on: RollSide,
}

impl ConditionReason {
    /// The facet a roll records: `condition:<id>:<effect>`.
    pub fn facet(&self) -> String {
        format!("condition:{}:{}", self.condition, apply_name(self.apply))
    }
}

/// The effect's word in a facet.
pub fn apply_name(apply: Apply) -> &'static str {
    match apply {
        Apply::Advantage => "advantage",
        Apply::Disadvantage => "disadvantage",
        Apply::AutoFail => "auto_fail",
        Apply::CritOnHit => "crit_on_hit",
        Apply::Penalty => "penalty",
    }
}

/// What a creature's conditions do to one roll.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RollModification {
    pub advantage: bool,
    pub disadvantage: bool,
    pub auto_fail: bool,
    /// The condition making a hit critical, if any.
    pub crit_on_hit: Option<String>,
    /// Subtracted from the total.
    pub penalty: i32,
    pub reasons: Vec<ConditionReason>,
    /// A distance-bound effect was decided by the attacker's answer.
    pub distance_declared: bool,
    /// A distance-bound effect was left out: nobody knows the distance.
    pub distance_unknown: bool,
}

/// What `roller`'s and `target`'s conditions do to one roll.
pub fn modify(_input: &RollInput<'_>) -> RollModification {
    RollModification::default()
}

/// How advantage ends up, from the roller's own choice and the conditions'.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Normal,
    Advantage,
    Disadvantage,
}

/// The system's rule for combining (R3): `cancel` makes any advantage with
/// any disadvantage a normal roll. A system with no rule keeps the roller's
/// choice: its conditions' advantage is still recorded as reasons.
pub fn combine(
    _rule: Option<AdvantageRule>,
    chosen: Edge,
    _modification: &RollModification,
) -> Edge {
    chosen
}

/// What a creature's conditions forbid, each with the condition forbidding it.
pub fn restrictions(_conditions: &EffectiveConditions) -> Vec<(Restriction, String)> {
    Vec::new()
}

/// A creature's speed under its conditions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeedOutcome {
    pub speed: u32,
    /// The conditions that changed it.
    pub reasons: Vec<String>,
    /// Standing up costs half of it (the condition named).
    pub stand_up_half: Option<String>,
}

/// `base` speed under the creature's conditions: a `set` wins (lowest), then
/// per-level reductions, never below 0.
pub fn speed(_conditions: &EffectiveConditions, base: u32) -> SpeedOutcome {
    SpeedOutcome {
        speed: base,
        reasons: Vec::new(),
        stand_up_half: None,
    }
}

#[cfg(test)]
#[path = "conditions_tests.rs"]
mod tests;
