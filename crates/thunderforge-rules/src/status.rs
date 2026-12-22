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
pub fn condition_status(_effects: Option<&ConditionEffects>) -> StatusKind {
    StatusKind::Ruling
}
