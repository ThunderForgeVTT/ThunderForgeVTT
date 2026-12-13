//! A system's `rewards` block (spec 106 R6).
//!
//! What a Game Master may grant a character in this ruleset beyond items,
//! boons and written rewards: its currencies and its advancement. Each unit
//! names where the system keeps the number, so the server adds to it and
//! takes it back without shared code ever naming a system's fields
//! (contract M5). A system that declares none offers items, boons and text
//! only; there is no shared currency to fall back on (spec 020).
//!
//! The schema types the shapes. [`validate_rewards_content`] also refuses a
//! unit whose slot or path the pack's own `data_types` does not declare, an
//! id used twice, and an id that is not short and plain.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::combat::slot_key;

/// One currency or advancement a character holds as a number.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RewardUnit {
    /// Stable id, unique across the block: `gp`, `xp`.
    pub id: String,
    /// What the Game Master reads: "Gold pieces".
    pub label: String,
    /// The short form after a number: "gp".
    #[serde(default)]
    pub short: Option<String>,
    /// The stored blob, as in `combat`: `resourceData`, `traitData`.
    pub slot: String,
    /// Where in it, dotted for nesting: `coins.gp`, `experience`.
    pub path: String,
}

/// The block itself. Either list may be absent or empty.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SystemRewards {
    #[serde(default)]
    pub currency: Vec<RewardUnit>,
    #[serde(default)]
    pub advancement: Vec<RewardUnit>,
}

/// Which list a unit came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewardUnitKind {
    Currency,
    Advancement,
}

impl SystemRewards {
    /// The unit `id`, and which list it is in.
    pub fn unit(&self, id: &str) -> Option<(RewardUnitKind, &RewardUnit)> {
        self.currency
            .iter()
            .find(|u| u.id == id)
            .map(|u| (RewardUnitKind::Currency, u))
            .or_else(|| {
                self.advancement
                    .iter()
                    .find(|u| u.id == id)
                    .map(|u| (RewardUnitKind::Advancement, u))
            })
    }

    /// Every unit, currencies first.
    pub fn units(&self) -> impl Iterator<Item = (RewardUnitKind, &RewardUnit)> {
        self.currency
            .iter()
            .map(|u| (RewardUnitKind::Currency, u))
            .chain(
                self.advancement
                    .iter()
                    .map(|u| (RewardUnitKind::Advancement, u)),
            )
    }
}

/// Whether the dotted `path` is declared under `slot` in `data_types`.
fn require_path(
    data_types: Option<&serde_json::Value>,
    at: &str,
    slot: &str,
    path: &str,
) -> Result<(), String> {
    let key = slot_key(slot);
    let Some(mut node) = data_types.and_then(|types| types.get(&key)) else {
        return Err(format!(
            "{at} names slot `{slot}`, which data_types does not declare"
        ));
    };
    if path.trim().is_empty() {
        return Err(format!("{at} must name a path"));
    }
    for part in path.split('.') {
        let Some(next) = node.get("properties").and_then(|p| p.get(part)) else {
            return Err(format!(
                "{at} names `{path}`, which data_types.{key} does not declare"
            ));
        };
        node = next;
    }
    let numeric = matches!(
        node.get("type").and_then(|t| t.as_str()),
        Some("integer") | Some("number")
    );
    if !numeric {
        return Err(format!(
            "{at}: `{path}` in data_types.{key} is not a number"
        ));
    }
    Ok(())
}

/// R6: a `rewards` block that is present must point at numbers the pack
/// declares, each unit once.
pub fn validate_rewards_content(instance: &serde_json::Value) -> Result<(), String> {
    let Some(block) = instance.get("rewards").filter(|b| !b.is_null()) else {
        return Ok(());
    };
    let rewards: SystemRewards =
        serde_json::from_value(block.clone()).map_err(|e| format!("rewards: {e}"))?;
    let data_types = instance.get("data_types");
    let mut seen: Vec<&str> = Vec::new();
    for (kind, unit) in rewards.units() {
        let list = match kind {
            RewardUnitKind::Currency => "currency",
            RewardUnitKind::Advancement => "advancement",
        };
        let at = format!("rewards.{list}.{}", unit.id);
        let plain = !unit.id.is_empty()
            && unit.id.len() <= 32
            && unit
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !plain {
            return Err(format!(
                "rewards.{list}: id `{}` must be 1 to 32 letters, digits, `_` or `-`",
                unit.id
            ));
        }
        if seen.contains(&unit.id.as_str()) {
            return Err(format!("{at}: the id is used twice"));
        }
        seen.push(&unit.id);
        if unit.label.trim().is_empty() {
            return Err(format!("{at}: label must not be empty"));
        }
        require_path(data_types, &at, &unit.slot, &unit.path)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "rewards_tests.rs"]
mod tests;
