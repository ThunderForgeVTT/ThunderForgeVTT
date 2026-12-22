//! Spec 126: what a manifest declares about conditions, criticals, saves,
//! damage traits and rules phrases (data-model.md "Pack data"), and the
//! checks that every declaration points at something the same manifest
//! declares (contracts/pack-manifest.md V1–V9).
//!
//! The vocabulary is closed and names no system's concepts (ADR-060): a roll
//! effect names the roll kinds and check groups the manifest's own `checks`
//! declare, a damage trait names its own `damageTypes`, a save names its own
//! check ids. Every object is `deny_unknown_fields` (ADR-029): a key nothing
//! reads is refused, never silently ignored. Every new field is optional, so
//! a manifest declaring none of it behaves as before (FR-042).

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

fn is_false(value: &bool) -> bool {
    !*value
}

/// What a condition does (R1). Absent on a condition: a label, as before.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConditionEffects {
    /// How it changes rolls by or against the creature.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rolls: Vec<RollEffect>,
    /// What it forbids: flagged, never refused (FR-003).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restrict: Vec<Restriction>,
    /// How it changes the creature's speed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<SpeedEffect>,
    /// Conditions that hold while this one does (derived, never stored; R4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub implies: Vec<String>,
    /// Damage traits it gives the creature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage: Option<ConditionDamage>,
    /// The parts of its rule the engine does not resolve, shown to people as
    /// reminders (US1-6) and counted by status (R12).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ruling: Vec<RulingItem>,
}

/// Whose roll an effect changes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RollSide {
    /// Rolls the creature makes.
    RollsBy,
    /// Rolls made against the creature.
    RollsAgainst,
}

/// The roll kinds an effect may change (`RollKind` less damage).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RollEffectKind {
    ToHit,
    Check,
}

/// What an effect does to a roll.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Apply {
    Advantage,
    Disadvantage,
    /// The roll fails without being compared.
    AutoFail,
    /// A hit is a critical hit (`rolls_against` `to_hit` only, V4).
    CritOnHit,
    /// Subtracted from the total: `value`, or `perLevel` × the level.
    Penalty,
}

/// A test the board can answer. Anything else is a `ruling`, never a `when`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RollWhen {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within_feet: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beyond_feet: Option<u32>,
    /// Only while the source of the condition is in the creature's sight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_in_sight: Option<bool>,
}

/// One change to rolls.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RollEffect {
    pub on: RollSide,
    pub kinds: Vec<RollEffectKind>,
    /// Check groups of the manifest's `checks` (`check` rolls only); empty
    /// is every group.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check_groups: Vec<String>,
    /// Check ids of the manifest's `checks`; empty is every check.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<RollWhen>,
    pub apply: Apply,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_level: Option<i32>,
}

/// What a condition forbids (a closed list).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Restriction {
    Actions,
    BonusActions,
    Reactions,
    Movement,
    Speech,
    /// Ends the creature's concentration (R9).
    Concentration,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StandUpCost {
    Half,
}

/// How a condition changes speed.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpeedEffect {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minus_per_level: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stand_up_cost: Option<StandUpCost>,
}

/// Damage traits a condition gives.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConditionDamage {
    /// Resistance to every damage type.
    #[serde(default, skip_serializing_if = "is_false")]
    pub resist_all: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub immune_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub immune_conditions: Vec<String>,
}

/// A part of a condition's rule left to people.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RulingItem {
    pub id: String,
    pub text: String,
}

/// A levelled condition (R4): applying it again raises the level.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConditionLevels {
    pub max: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<u8>,
}

/// What a critical hit is (R2, owner decision O1).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CombatCritical {
    /// The natural faces that crit by default.
    pub natural: Vec<u8>,
    /// `slot.field` holding a creature's lowest natural roll that crits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_from: Option<String>,
    /// The default damage mode; a world may choose the other (R7b).
    pub damage: CriticalDamage,
}

/// How critical damage is computed.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CriticalDamage {
    /// The damage dice twice, modifiers once.
    RollDiceTwice,
    /// Rolled once, the whole total doubled.
    DoubleTotal,
}

impl CriticalDamage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RollDiceTwice => "roll_dice_twice",
            Self::DoubleTotal => "double_total",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "roll_dice_twice" => Some(Self::RollDiceTwice),
            "double_total" => Some(Self::DoubleTotal),
            _ => None,
        }
    }
}

/// How advantage and disadvantage combine (R3).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AdvantageRule {
    /// Any advantage and any disadvantage together give a normal roll.
    Cancel,
}

/// How saves are rolled (R6).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CombatSaves {
    /// Save ability → the check id rolled for it.
    pub checks: BTreeMap<String, String>,
    /// `slot.field` holding a caster's save DC.
    pub dc_from: String,
    /// `slot.field` holding a creature's standing save modifiers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modifiers_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concentration: Option<ConcentrationRule>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConcentrationRule {
    /// A key of `checks`.
    pub ability: String,
    pub dc: ConcentrationDc,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConcentrationDc {
    pub base: i32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub half_damage: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i32>,
}

/// Where a creature's damage traits are read, and the arithmetic (R10).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DamageTraitsRule {
    pub resistances: String,
    pub vulnerabilities: String,
    pub immunities: String,
    pub condition_immunities: String,
    pub rounding: Rounding,
    #[serde(default)]
    pub order: Vec<TraitStep>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rounding {
    Down,
    Up,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TraitStep {
    HalfOnSuccess,
    Resistance,
    Vulnerability,
}

/// One sentence form the book reader matches whole (R17).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RulesPhrase {
    pub id: String,
    pub kind: PhraseKind,
    /// Literal words with typed slots (`{ability}`, `{dc}`, …).
    pub template: String,
    /// A `RulesBlock` fragment.
    #[serde(default)]
    pub yields: Value,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PhraseKind {
    Spell,
    Creature,
    Ability,
    Item,
}

/// The slots a phrase template may use (V7).
pub const PHRASE_SLOTS: &[&str] = &[
    "ability",
    "area",
    "dc",
    "condition",
    "damageType",
    "damageTypes",
    "dice",
    "n",
];

/// The new `combat` keys, read leniently: a block that does not parse
/// declares nothing (refusing it is [`validate_rules_content`]'s job).
#[derive(Debug, Clone, Default)]
pub struct CombatRules {
    pub critical: Option<CombatCritical>,
    pub advantage: Option<AdvantageRule>,
    pub saves: Option<CombatSaves>,
    pub damage_traits: Option<DamageTraitsRule>,
}

impl CombatRules {
    pub fn from_manifest(manifest: &Value) -> Self {
        let combat = manifest.get("combat");
        let read = |key: &str| combat.and_then(|c| c.get(key)).filter(|v| !v.is_null());
        Self {
            critical: read("critical").and_then(|v| serde_json::from_value(v.clone()).ok()),
            advantage: read("advantage").and_then(|v| serde_json::from_value(v.clone()).ok()),
            saves: read("saves").and_then(|v| serde_json::from_value(v.clone()).ok()),
            damage_traits: read("damageTraits")
                .and_then(|v| serde_json::from_value(v.clone()).ok()),
        }
    }
}

/// `resourceData` → `resource_data`.
fn slot_key(slot: &str) -> String {
    let mut out = String::with_capacity(slot.len() + 4);
    for ch in slot.chars() {
        if ch.is_ascii_uppercase() {
            out.push('_');
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Whether `slot.field` is a property the manifest's `data_types` declares.
pub fn field_path_exists(manifest: &Value, path: &str) -> bool {
    let Some((slot, field)) = path.split_once('.') else {
        return false;
    };
    manifest
        .get("data_types")
        .and_then(|types| types.get(slot_key(slot)))
        .and_then(|data_type| data_type.get("properties"))
        .and_then(|properties| properties.get(field))
        .is_some()
}

/// Reads a `slot.field` path out of an actor's system data (keyed by slot).
pub fn read_field_path<'a>(system_data: &'a Value, path: &str) -> Option<&'a Value> {
    let (slot, field) = path.split_once('.')?;
    system_data
        .get(slot_key(slot))
        .or_else(|| system_data.get(slot))
        .and_then(|data| data.get(field))
        .filter(|v| !v.is_null())
}

fn ids(manifest: &Value, key: &str, field: &str) -> BTreeSet<String> {
    manifest
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get(field).and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Every problem with a manifest's spec-126 content, each naming what is
/// wrong and where (contracts/pack-manifest.md V1–V9). Empty when usable.
pub fn validate_rules_content(manifest: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    let check_ids = ids(manifest, "checks", "id");
    let check_groups = ids(manifest, "checks", "group");
    let damage_types = ids(manifest, "damageTypes", "id");
    let condition_ids = ids(manifest, "conditions", "id");

    let mut implies: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let conditions = manifest
        .get("conditions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for condition in &conditions {
        let Some(id) = condition.get("id").and_then(Value::as_str) else {
            continue;
        };
        let levels = match condition.get("levels").filter(|v| !v.is_null()) {
            None => None,
            Some(raw) => match serde_json::from_value::<ConditionLevels>(raw.clone()) {
                Ok(levels) => {
                    if levels.max == 0 {
                        errors.push(format!("conditions.{id}.levels: max must be at least 1"));
                    }
                    Some(levels)
                }
                Err(e) => {
                    errors.push(format!("conditions.{id}.levels: {e}"));
                    None
                }
            },
        };
        let Some(raw) = condition.get("effects").filter(|v| !v.is_null()) else {
            continue;
        };
        let effects = match serde_json::from_value::<ConditionEffects>(raw.clone()) {
            Ok(effects) => effects,
            Err(e) => {
                errors.push(format!("conditions.{id}.effects: {e}"));
                continue;
            }
        };
        let at = format!("conditions.{id}.effects");
        for (i, roll) in effects.rolls.iter().enumerate() {
            let at = format!("{at}.rolls[{i}]");
            for group in &roll.check_groups {
                if !check_groups.contains(group) {
                    errors.push(format!(
                        "{at}: check group \"{group}\" is not a group of checks"
                    ));
                }
            }
            for check in &roll.checks {
                if !check_ids.contains(check) {
                    errors.push(format!("{at}: check \"{check}\" is not declared in checks"));
                }
            }
            if roll.apply == Apply::CritOnHit
                && (roll.on != RollSide::RollsAgainst || roll.kinds != [RollEffectKind::ToHit])
            {
                errors.push(format!(
                    "{at}: crit_on_hit is only for rolls_against with kinds [to_hit]"
                ));
            }
            if roll.apply == Apply::Penalty && roll.value.is_none() && roll.per_level.is_none() {
                errors.push(format!("{at}: a penalty needs a value or perLevel"));
            }
            if roll.per_level.is_some() && levels.is_none() {
                errors.push(format!(
                    "{at}: perLevel needs the condition \"{id}\" to declare levels"
                ));
            }
        }
        if effects.speed.and_then(|s| s.minus_per_level).is_some() && levels.is_none() {
            errors.push(format!(
                "{at}.speed: minusPerLevel needs the condition \"{id}\" to declare levels"
            ));
        }
        for implied in &effects.implies {
            if !condition_ids.contains(implied) {
                errors.push(format!(
                    "{at}.implies: condition \"{implied}\" is not declared"
                ));
            }
        }
        if let Some(damage) = &effects.damage {
            for kind in &damage.immune_types {
                if !damage_types.contains(kind) {
                    errors.push(format!(
                        "{at}.damage: damage type \"{kind}\" is not declared in damageTypes"
                    ));
                }
            }
            for other in &damage.immune_conditions {
                if !condition_ids.contains(other) {
                    errors.push(format!(
                        "{at}.damage: condition \"{other}\" is not declared"
                    ));
                }
            }
        }
        let mut rulings = BTreeSet::new();
        for item in &effects.ruling {
            if !rulings.insert(item.id.as_str()) {
                errors.push(format!(
                    "{at}.ruling: the id \"{}\" is used twice in condition \"{id}\"",
                    item.id
                ));
            }
            if item.text.trim().is_empty() {
                errors.push(format!("{at}.ruling.{}: text is required", item.id));
            }
        }
        implies.insert(id.to_string(), effects.implies.clone());
    }
    if let Some(cycle) = find_cycle(&implies) {
        errors.push(format!(
            "conditions: implied conditions form a cycle: {}",
            cycle.join(" → ")
        ));
    }

    validate_combat(manifest, &check_ids, &mut errors);
    validate_phrases(manifest, &mut errors);
    errors
}

/// The first cycle in the `implies` graph, as the ids around it.
fn find_cycle(graph: &BTreeMap<String, Vec<String>>) -> Option<Vec<String>> {
    fn visit(
        node: &str,
        graph: &BTreeMap<String, Vec<String>>,
        path: &mut Vec<String>,
        done: &mut BTreeSet<String>,
    ) -> Option<Vec<String>> {
        if let Some(start) = path.iter().position(|n| n == node) {
            let mut cycle = path[start..].to_vec();
            cycle.push(node.to_string());
            return Some(cycle);
        }
        if done.contains(node) {
            return None;
        }
        path.push(node.to_string());
        for next in graph.get(node).into_iter().flatten() {
            if let Some(cycle) = visit(next, graph, path, done) {
                return Some(cycle);
            }
        }
        path.pop();
        done.insert(node.to_string());
        None
    }
    let mut done = BTreeSet::new();
    for node in graph.keys() {
        if let Some(cycle) = visit(node, graph, &mut Vec::new(), &mut done) {
            return Some(cycle);
        }
    }
    None
}

fn validate_combat(manifest: &Value, check_ids: &BTreeSet<String>, errors: &mut Vec<String>) {
    let Some(combat) = manifest.get("combat").filter(|v| !v.is_null()) else {
        return;
    };
    let require_path = |at: &str, path: &str, errors: &mut Vec<String>| {
        if !field_path_exists(manifest, path) {
            errors.push(format!(
                "{at} names \"{path}\", which data_types does not declare"
            ));
        }
    };
    if let Some(raw) = combat.get("critical").filter(|v| !v.is_null()) {
        match serde_json::from_value::<CombatCritical>(raw.clone()) {
            Err(e) => errors.push(format!("combat.critical: {e}")),
            Ok(critical) => {
                if critical.natural.is_empty() {
                    errors.push("combat.critical.natural: at least one face is needed".into());
                }
                for face in &critical.natural {
                    if *face == 0 {
                        errors.push(format!(
                            "combat.critical.natural: face {face} is not on any die"
                        ));
                    }
                }
                if let Some(path) = &critical.range_from {
                    require_path("combat.critical.rangeFrom", path, errors);
                }
            }
        }
    }
    if let Some(raw) = combat.get("advantage").filter(|v| !v.is_null())
        && let Err(e) = serde_json::from_value::<AdvantageRule>(raw.clone())
    {
        errors.push(format!("combat.advantage: {e}"));
    }
    if let Some(raw) = combat.get("saves").filter(|v| !v.is_null()) {
        match serde_json::from_value::<CombatSaves>(raw.clone()) {
            Err(e) => errors.push(format!("combat.saves: {e}")),
            Ok(saves) => {
                for (ability, check) in &saves.checks {
                    if !check_ids.contains(check) {
                        errors.push(format!(
                            "combat.saves.checks.{ability}: check \"{check}\" is not declared in checks"
                        ));
                    }
                }
                require_path("combat.saves.dcFrom", &saves.dc_from, errors);
                if let Some(path) = &saves.modifiers_from {
                    require_path("combat.saves.modifiersFrom", path, errors);
                }
                if let Some(concentration) = &saves.concentration
                    && !saves.checks.contains_key(&concentration.ability)
                {
                    errors.push(format!(
                        "combat.saves.concentration: ability \"{}\" is not a key of combat.saves.checks",
                        concentration.ability
                    ));
                }
            }
        }
    }
    if let Some(raw) = combat.get("damageTraits").filter(|v| !v.is_null()) {
        match serde_json::from_value::<DamageTraitsRule>(raw.clone()) {
            Err(e) => errors.push(format!("combat.damageTraits: {e}")),
            Ok(traits) => {
                for (key, path) in [
                    ("resistances", &traits.resistances),
                    ("vulnerabilities", &traits.vulnerabilities),
                    ("immunities", &traits.immunities),
                    ("conditionImmunities", &traits.condition_immunities),
                ] {
                    require_path(&format!("combat.damageTraits.{key}"), path, errors);
                }
            }
        }
    }
}

/// The slot names of a template, in order.
pub fn template_slots(template: &str) -> Vec<&str> {
    let mut slots = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        slots.push(&after[..close]);
        rest = &after[close + 1..];
    }
    slots
}

fn validate_phrases(manifest: &Value, errors: &mut Vec<String>) {
    let Some(raw) = manifest.get("rulesPhrases").filter(|v| !v.is_null()) else {
        return;
    };
    let phrases = match serde_json::from_value::<Vec<RulesPhrase>>(raw.clone()) {
        Ok(phrases) => phrases,
        Err(e) => {
            errors.push(format!("rulesPhrases: {e}"));
            return;
        }
    };
    let mut ids = BTreeSet::new();
    let mut templates = BTreeSet::new();
    for phrase in &phrases {
        let at = format!("rulesPhrases.{}", phrase.id);
        if !ids.insert(phrase.id.as_str()) {
            errors.push(format!("{at}: the id is used twice"));
        }
        let normalised = phrase.template.trim().to_lowercase();
        if !templates.insert(normalised) {
            errors.push(format!("{at}: its template repeats an earlier phrase's"));
        }
        let mut literal = phrase.template.clone();
        for slot in template_slots(&phrase.template) {
            if !PHRASE_SLOTS.contains(&slot) {
                errors.push(format!(
                    "{at}: slot {{{slot}}} is not one of {PHRASE_SLOTS:?}"
                ));
            }
            literal = literal.replace(&format!("{{{slot}}}"), " ");
        }
        if !literal.chars().any(char::is_alphabetic) {
            errors.push(format!("{at}: a template needs at least one literal word"));
        }
    }
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
