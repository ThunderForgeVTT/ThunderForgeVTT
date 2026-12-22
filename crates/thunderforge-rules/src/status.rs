//! Rules status (spec 126 R12): how much of an entry the engine runs,
//! derived from its data alone, never stored.

use serde::{Deserialize, Serialize};

use crate::manifest::ConditionEffects;

/// Runs, runs partly, or needs a ruling.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum StatusKind {
    Runs,
    Partly,
    Ruling,
}

/// A condition's status (R12): from its effects plus its `ruling` list.
/// Something expressed and nothing left to people runs; something expressed
/// and something left is partly; nothing expressed needs a ruling.
pub fn condition_status(effects: Option<&ConditionEffects>) -> StatusKind {
    let Some(effects) = effects else {
        return StatusKind::Ruling;
    };
    let expressed = !effects.rolls.is_empty()
        || !effects.restrict.is_empty()
        || effects.speed.is_some()
        || !effects.implies.is_empty()
        || effects.damage.is_some();
    match (expressed, effects.ruling.is_empty()) {
        (true, true) => StatusKind::Runs,
        (true, false) => StatusKind::Partly,
        (false, _) => StatusKind::Ruling,
    }
}

use crate::block::{MissingKind, Part, PartRef, RulesBlock};

/// A part of an entry's rule the engine does not run (R12).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Unexpressed {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_kind: Option<MissingKind>,
}

/// An entry's status, derived (FR-031), with what it leaves to people.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RulesStatus {
    pub status: StatusKind,
    pub unexpressed: Vec<Unexpressed>,
    /// A Game Master marked it "needs a ruling" (FR-032).
    pub marked_by_gm: bool,
}

fn expresses_something(block: &RulesBlock) -> bool {
    block.save.is_some()
        || block.repeat.is_some()
        || block.concentration
        || block.duration.is_some()
        || block.critical.is_some()
}

fn unexpressed(part: &Part) -> Unexpressed {
    Unexpressed {
        text: part.text.clone(),
        missing_kind: part.missing_kind,
    }
}

/// An ability's or item's status (R12, FR-031, FR-032).
///
/// - A Game Master's mark is `ruling`, whatever the data says: a mark only
///   ever lowers.
/// - A reference the manifest does not declare is `ruling`, naming it.
/// - With parts: every part expressed and none guessed runs; some expressed
///   is partly; none is ruling.
/// - Without parts: text no one has read never runs (partly when the block
///   expresses something, ruling when it does not); a block with no text
///   behind it runs when it expresses something.
pub fn of(
    block: Option<&RulesBlock>,
    has_text: bool,
    manifest: &serde_json::Value,
    mark: Option<&str>,
) -> RulesStatus {
    let mut out = derive(block, has_text, manifest);
    if let Some(note) = mark {
        out.status = StatusKind::Ruling;
        out.marked_by_gm = true;
        if !note.trim().is_empty() {
            out.unexpressed.push(Unexpressed {
                text: note.trim().to_string(),
                missing_kind: None,
            });
        }
    }
    out
}

fn derive(block: Option<&RulesBlock>, has_text: bool, manifest: &serde_json::Value) -> RulesStatus {
    let ruling = |unexpressed| RulesStatus {
        status: StatusKind::Ruling,
        unexpressed,
        marked_by_gm: false,
    };
    let Some(block) = block else {
        return ruling(Vec::new());
    };
    if let Err(errors) = block.validate(manifest) {
        return ruling(
            errors
                .into_iter()
                .map(|text| Unexpressed {
                    text,
                    missing_kind: None,
                })
                .collect(),
        );
    }
    if block.parts.is_empty() {
        let status = match (expresses_something(block), has_text) {
            (false, _) => StatusKind::Ruling,
            (true, true) => StatusKind::Partly,
            (true, false) => StatusKind::Runs,
        };
        return RulesStatus {
            status,
            unexpressed: Vec::new(),
            marked_by_gm: false,
        };
    }
    let (done, left): (Vec<&Part>, Vec<&Part>) = block
        .parts
        .iter()
        .partition(|p| matches!(p.expressed_by, Some(PartRef(_))) && !p.guessed);
    let status = match (done.is_empty(), left.is_empty()) {
        (false, true) => StatusKind::Runs,
        (false, false) => StatusKind::Partly,
        (true, _) => StatusKind::Ruling,
    };
    RulesStatus {
        status,
        unexpressed: left.into_iter().map(unexpressed).collect(),
        marked_by_gm: false,
    }
}

/// A condition's status with its ruling items as what it leaves to people.
pub fn of_condition(effects: Option<&ConditionEffects>, mark: Option<&str>) -> RulesStatus {
    let mut out = RulesStatus {
        status: condition_status(effects),
        unexpressed: effects
            .map(|e| {
                e.ruling
                    .iter()
                    .map(|r| Unexpressed {
                        text: r.text.clone(),
                        missing_kind: None,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        marked_by_gm: false,
    };
    if let Some(note) = mark {
        out.status = StatusKind::Ruling;
        out.marked_by_gm = true;
        if !note.trim().is_empty() {
            out.unexpressed.push(Unexpressed {
                text: note.trim().to_string(),
                missing_kind: None,
            });
        }
    }
    out
}

/// One kind's counts.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KindCoverage {
    pub kind: String,
    pub runs: u32,
    pub partly: u32,
    pub ruling: u32,
    /// Of `ruling`, those a Game Master marked.
    pub marked_by_gm: u32,
    pub total: u32,
}

/// A missing kind and how many entries lack it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MissingCount {
    pub missing_kind: MissingKind,
    pub entries: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    /// In first-seen order.
    pub kinds: Vec<KindCoverage>,
    /// Most entries first; an entry counts once per kind it lacks.
    pub missing: Vec<MissingCount>,
}

/// Statuses summed per kind, and the missing kinds ranked (R14).
pub fn coverage(entries: &[(String, RulesStatus)]) -> Coverage {
    let mut out = Coverage::default();
    let mut missing: std::collections::BTreeMap<MissingKind, u32> = Default::default();
    for (kind, status) in entries {
        let at = match out.kinds.iter().position(|k| &k.kind == kind) {
            Some(at) => at,
            None => {
                out.kinds.push(KindCoverage {
                    kind: kind.clone(),
                    runs: 0,
                    partly: 0,
                    ruling: 0,
                    marked_by_gm: 0,
                    total: 0,
                });
                out.kinds.len() - 1
            }
        };
        let k = &mut out.kinds[at];
        k.total += 1;
        match status.status {
            StatusKind::Runs => k.runs += 1,
            StatusKind::Partly => k.partly += 1,
            StatusKind::Ruling => k.ruling += 1,
        }
        if status.marked_by_gm {
            k.marked_by_gm += 1;
        }
        let kinds: std::collections::BTreeSet<MissingKind> = status
            .unexpressed
            .iter()
            .filter_map(|u| u.missing_kind)
            .collect();
        for m in kinds {
            *missing.entry(m).or_default() += 1;
        }
    }
    let mut ranked: Vec<MissingCount> = missing
        .into_iter()
        .map(|(missing_kind, entries)| MissingCount {
            missing_kind,
            entries,
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.entries
            .cmp(&a.entries)
            .then(a.missing_kind.cmp(&b.missing_kind))
    });
    out.missing = ranked;
    out
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
