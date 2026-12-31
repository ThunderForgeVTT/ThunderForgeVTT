//! A system's `actor_summary` block (spec 132, research R2).
//!
//! A gallery of actors shows and filters by level, class, race and creature
//! type. Which fields of a sheet hold them, and what the system calls them, is
//! the pack's to say. Shared code reads this declaration and never names a
//! system's field itself. A fact that isn't declared has no filter.
//!
//! A summary is read from the sheet each time and never stored.

use crate::combat::{require_field, slot_key};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `actor_summary` block.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SystemActorSummary {
    /// A whole number that grows with an actor: a level, a tier.
    #[serde(default)]
    pub level: Option<SummaryFact>,
    /// What a player character does: a class, a playbook.
    #[serde(default)]
    pub class: Option<SummaryFact>,
    #[serde(default)]
    pub race: Option<SummaryFact>,
    /// What kind of creature an NPC is.
    #[serde(default, rename = "type")]
    pub creature_type: Option<SummaryFact>,
}

/// One fact: the system's own word for it, and where it is written. The first
/// source that holds a value wins.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SummaryFact {
    pub label: String,
    pub sources: Vec<SummarySource>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SummarySource {
    pub slot: String,
    pub field: String,
    /// The field is a list of objects, and this names the property to read
    /// from each of them.
    #[serde(default)]
    pub each: Option<String>,
}

/// The largest number taken for a level. Nothing plays higher, and a sheet
/// can hold anything.
const HIGHEST_LEVEL: i64 = 1_000;

impl SystemActorSummary {
    /// The block of a manifest that has been read as JSON, or an empty one.
    pub fn from_manifest(manifest: &Value) -> Self {
        manifest
            .get("actor_summary")
            .and_then(|block| serde_json::from_value(block.clone()).ok())
            .unwrap_or_default()
    }

    fn facts(&self) -> [(&'static str, Option<&SummaryFact>); 4] {
        [
            ("level", self.level.as_ref()),
            ("class", self.class.as_ref()),
            ("race", self.race.as_ref()),
            ("type", self.creature_type.as_ref()),
        ]
    }
}

impl SummaryFact {
    /// Every text the first source with one holds, trimmed, in sheet order
    /// and without repeats. `sheet` answers for a slot's column name, such as
    /// `trait_data`.
    pub fn texts<'a>(&self, sheet: impl Fn(&str) -> Option<&'a Value>) -> Vec<String> {
        for source in &self.sources {
            let mut found: Vec<String> = Vec::new();
            for value in source.values(&sheet) {
                let Some(text) = value.as_str().map(str::trim).filter(|t| !t.is_empty()) else {
                    continue;
                };
                if !found.iter().any(|had| had == text) {
                    found.push(text.to_string());
                }
            }
            if !found.is_empty() {
                return found;
            }
        }
        Vec::new()
    }

    /// The first whole number a source holds.
    pub fn number<'a>(&self, sheet: impl Fn(&str) -> Option<&'a Value>) -> Option<i32> {
        self.sources.iter().find_map(|source| {
            source.values(&sheet).into_iter().find_map(|value| {
                value
                    .as_i64()
                    .filter(|n| (0..=HIGHEST_LEVEL).contains(n))
                    .and_then(|n| i32::try_from(n).ok())
            })
        })
    }
}

impl SummarySource {
    fn values<'a>(&self, sheet: impl Fn(&str) -> Option<&'a Value>) -> Vec<&'a Value> {
        let Some(value) = sheet(&slot_key(&self.slot)).and_then(|slot| slot.get(&self.field))
        else {
            return Vec::new();
        };
        match &self.each {
            None => vec![value],
            Some(property) => value
                .as_array()
                .map(|items| items.iter().filter_map(|i| i.get(property)).collect())
                .unwrap_or_default(),
        }
    }
}

/// A block that is present must carry labels and point at fields the pack
/// declares.
pub fn validate_actor_summary_content(instance: &Value) -> Result<(), String> {
    let Some(block) = instance.get("actor_summary").filter(|b| !b.is_null()) else {
        return Ok(());
    };
    let summary: SystemActorSummary =
        serde_json::from_value(block.clone()).map_err(|e| format!("actor_summary: {e}"))?;
    let data_types = instance.get("data_types");
    for (key, fact) in summary.facts() {
        let Some(fact) = fact else { continue };
        let path = format!("actor_summary.{key}");
        if fact.label.trim().is_empty() {
            return Err(format!("{path}.label must not be empty"));
        }
        if fact.sources.is_empty() {
            return Err(format!("{path}.sources must name at least one field"));
        }
        for (index, source) in fact.sources.iter().enumerate() {
            let path = format!("{path}.sources[{index}]");
            require_field(data_types, &path, &source.slot, &source.field)?;
            if let Some(property) = &source.each {
                let declared = data_types
                    .and_then(|types| types.get(slot_key(&source.slot)))
                    .and_then(|slot| slot.pointer("/properties"))
                    .and_then(|p| p.get(&source.field))
                    .and_then(|field| field.pointer("/items/properties"))
                    .and_then(|p| p.get(property))
                    .is_some();
                if !declared {
                    return Err(format!(
                        "{path} reads `{property}` from each item of `{}`, which its items do not declare",
                        source.field
                    ));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "actor_summary_tests.rs"]
mod tests;
