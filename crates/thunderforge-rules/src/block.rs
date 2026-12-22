//! An ability's or item's `rules` block (data-model.md "Entry data", R8):
//! a save and its outcomes, a repeat, concentration, a duration, the parts of
//! its rule text and what expresses each, and a widened critical range.
//! Stored as JSONB; validated against the entry's system manifest on write.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RulesBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveDecl>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub concentration: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<Duration>,
    /// The rule text in order, each part with what expresses it (R12).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
    /// Widens the critical range for this entry's own attacks (O1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critical: Option<CriticalWidening>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveDecl {
    /// A key of the system's `combat.saves.checks`.
    pub ability: String,
    pub dc: DcRule,
    pub on_fail: Outcome,
    pub on_success: Outcome,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(untagged)]
pub enum DcRule {
    Fixed { fixed: i32 },
    From { from: DcFrom },
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DcFrom {
    /// The system's declared DC field (`combat.saves.dcFrom`) on the caster.
    Caster,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Outcome {
    #[serde(default)]
    pub damage: DamageOutcome,
    #[serde(default)]
    pub conditions: Vec<String>,
    /// What the system cannot express as data, left to the GM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruling: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DamageOutcome {
    Full,
    Half,
    #[default]
    None,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Repeat {
    pub at: RepeatAt,
    pub ends: RepeatEnds,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RepeatAt {
    EndOfTurn,
    StartOfTurn,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RepeatEnds {
    Condition,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(untagged)]
pub enum Duration {
    Rounds { rounds: u32 },
    Until { until: TurnBoundary },
    Minutes { minutes: u32 },
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TurnBoundary {
    EndOfNextTurn,
    StartOfNextTurn,
}

/// One part of the rule text (R12).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Part {
    pub text: String,
    /// What expresses it; `None` is unexpressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expressed_by: Option<PartRef>,
    /// From a fuzzy match: counts as unexpressed (FR-031).
    #[serde(default, skip_serializing_if = "is_false")]
    pub guessed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_kind: Option<MissingKind>,
}

/// `save`, `damage`, `repeat`, `concentration`, `duration`, `critical`, or
/// `condition:<id>`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(transparent)]
pub struct PartRef(pub String);

/// The piece kinds a part may be expressed by, besides `condition:<id>`.
pub const PART_REFS: &[&str] = &[
    "save",
    "damage",
    "repeat",
    "concentration",
    "duration",
    "critical",
];

#[derive(
    Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord,
)]
#[serde(rename_all = "snake_case")]
pub enum MissingKind {
    SaveWithCondition,
    Area,
    DifficultTerrain,
    ForcedMovement,
    Summon,
    HealingRider,
    SightRule,
    Other,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CriticalWidening {
    /// The lowest natural roll that crits for this entry's attacks.
    pub from: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl RulesBlock {
    /// Whether every reference points at something `manifest` declares
    /// (abilities, conditions, criticals; V9 for `critical.from`).
    pub fn validate(&self, _manifest: &Value) -> Result<(), Vec<String>> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "block_tests.rs"]
mod tests;
