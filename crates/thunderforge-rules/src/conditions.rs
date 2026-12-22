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
pub fn effective(rows: &[HeldRow], declared: &[ConditionRules]) -> EffectiveConditions {
    let declared: BTreeMap<String, ConditionRules> = declared
        .iter()
        .map(|rules| (rules.id.clone(), rules.clone()))
        .collect();
    let mut held: BTreeMap<String, InForce> = BTreeMap::new();
    for row in rows {
        let Some(rules) = declared.get(&row.condition_id) else {
            continue;
        };
        let entry = held.entry(row.condition_id.clone()).or_default();
        if !entry.sources.contains(&row.source_key) {
            entry.sources.push(row.source_key.clone());
        }
        if let Some(levels) = rules.levels {
            let level = row.level.unwrap_or(1).clamp(1, levels.max.max(1));
            entry.level = Some(entry.level.map_or(level, |l| l.max(level)));
        }
    }
    // Implications, breadth first from what is held directly; a condition
    // already in force is not walked again, so a cycle ends.
    let mut queue: Vec<String> = held.keys().cloned().collect();
    while let Some(id) = queue.pop() {
        let implies = declared
            .get(&id)
            .and_then(|rules| rules.effects.as_ref())
            .map(|effects| effects.implies.clone())
            .unwrap_or_default();
        for implied in implies {
            if !declared.contains_key(&implied) {
                continue;
            }
            let fresh = !held.contains_key(&implied);
            let entry = held.entry(implied.clone()).or_default();
            if !entry.implied_by.contains(&id) {
                entry.implied_by.push(id.clone());
            }
            if fresh {
                if let Some(levels) = declared.get(&implied).and_then(|r| r.levels) {
                    entry.level = Some(1u8.min(levels.max.max(1)));
                }
                queue.push(implied);
            }
        }
    }
    EffectiveConditions { held, declared }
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
pub fn modify(input: &RollInput<'_>) -> RollModification {
    let mut out = RollModification::default();
    for (side, conditions) in [
        (RollSide::RollsBy, input.roller),
        (RollSide::RollsAgainst, input.target),
    ] {
        let Some(conditions) = conditions else {
            continue;
        };
        for (id, in_force) in &conditions.held {
            let Some(effects) = conditions.rules_of(id).and_then(|r| r.effects.as_ref()) else {
                continue;
            };
            for effect in &effects.rolls {
                if effect.on != side || !effect.kinds.contains(&input.kind) {
                    continue;
                }
                if input.kind == RollEffectKind::Check {
                    if !effect.check_groups.is_empty()
                        && !input
                            .check_group
                            .is_some_and(|g| effect.check_groups.iter().any(|x| x == g))
                    {
                        continue;
                    }
                    if !effect.checks.is_empty()
                        && !input
                            .check_id
                            .is_some_and(|c| effect.checks.iter().any(|x| x == c))
                    {
                        continue;
                    }
                }
                if let Some(when) = &effect.when {
                    if when.source_in_sight == Some(true) && input.source_in_sight == Some(false) {
                        continue;
                    }
                    if when.within_feet.is_some() || when.beyond_feet.is_some() {
                        let holds = match input.distance {
                            Distance::Measured(feet) => {
                                when.within_feet.is_none_or(|n| feet <= n as f64 + 1e-6)
                                    && when.beyond_feet.is_none_or(|n| feet > n as f64 + 1e-6)
                            }
                            Distance::Declared { within } => {
                                out.distance_declared = true;
                                (when.within_feet.is_none() || within)
                                    && (when.beyond_feet.is_none() || !within)
                            }
                            Distance::Unknown => {
                                out.distance_unknown = true;
                                false
                            }
                        };
                        if !holds {
                            continue;
                        }
                    }
                }
                match effect.apply {
                    Apply::Advantage => out.advantage = true,
                    Apply::Disadvantage => out.disadvantage = true,
                    Apply::AutoFail => out.auto_fail = true,
                    Apply::CritOnHit => {
                        if out.crit_on_hit.is_none() {
                            out.crit_on_hit = Some(id.clone());
                        }
                    }
                    Apply::Penalty => {
                        let level = i32::from(in_force.level.unwrap_or(1));
                        out.penalty += effect.value.unwrap_or(0)
                            + effect.per_level.map_or(0, |per| per * level);
                    }
                }
                let reason = ConditionReason {
                    condition: id.clone(),
                    apply: effect.apply,
                    on: side,
                };
                if !out.reasons.contains(&reason) {
                    out.reasons.push(reason);
                }
            }
        }
    }
    out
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
pub fn combine(rule: Option<AdvantageRule>, chosen: Edge, modification: &RollModification) -> Edge {
    match rule {
        None => chosen,
        Some(AdvantageRule::Cancel) => {
            let advantage = chosen == Edge::Advantage || modification.advantage;
            let disadvantage = chosen == Edge::Disadvantage || modification.disadvantage;
            match (advantage, disadvantage) {
                (true, false) => Edge::Advantage,
                (false, true) => Edge::Disadvantage,
                _ => Edge::Normal,
            }
        }
    }
}

/// What a creature's conditions forbid, each with the condition forbidding it.
pub fn restrictions(conditions: &EffectiveConditions) -> Vec<(Restriction, String)> {
    let mut out = Vec::new();
    for id in conditions.held.keys() {
        let Some(effects) = conditions.rules_of(id).and_then(|r| r.effects.as_ref()) else {
            continue;
        };
        for restriction in &effects.restrict {
            out.push((*restriction, id.clone()));
        }
    }
    out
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
pub fn speed(conditions: &EffectiveConditions, base: u32) -> SpeedOutcome {
    let mut out = SpeedOutcome {
        speed: base,
        reasons: Vec::new(),
        stand_up_half: None,
    };
    let mut set: Option<u32> = None;
    let mut minus: u32 = 0;
    for (id, in_force) in &conditions.held {
        let Some(effect) = conditions
            .rules_of(id)
            .and_then(|r| r.effects.as_ref())
            .and_then(|e| e.speed)
        else {
            continue;
        };
        if let Some(value) = effect.set {
            set = Some(set.map_or(value, |s| s.min(value)));
            out.reasons.push(id.clone());
        }
        if let Some(per) = effect.minus_per_level {
            minus =
                minus.saturating_add(per.saturating_mul(u32::from(in_force.level.unwrap_or(1))));
            out.reasons.push(id.clone());
        }
        if effect.stand_up_cost.is_some() && out.stand_up_half.is_none() {
            out.stand_up_half = Some(id.clone());
        }
    }
    out.speed = match set {
        Some(value) => value.min(base),
        None => base.saturating_sub(minus),
    };
    out.reasons.dedup();
    out
}

#[cfg(test)]
#[path = "conditions_tests.rs"]
mod tests;
