//! Damage and healing as one server operation (spec 046 research R5, R9).
//!
//! Before this, a creature's hit points changed only by somebody rewriting
//! the whole of its resource blob with `updateActorSystemData`: nothing spent
//! temporary hit points, nothing stopped at zero, two writes racing each other
//! lost one, and a creature at zero kept taking turns. This is the one path
//! damage takes — the Game Master's Damage and Heal buttons now, a taken offer
//! and auto-apply later — so each of those is the same arithmetic, the same
//! lock and the same announcement.
//!
//! # What it does, in order
//!
//! 1. Locks the record it writes (`SELECT … FOR UPDATE`), so two changes that
//!    land together are applied one after the other against what the first
//!    left (spec edge case "two attacks at once").
//! 2. Reads the pack's declared hit-point fields (contract M1: a pack that
//!    declares none has no damage operation, and says so).
//! 3. Spends temporary hit points first, bounds current at zero, and bounds
//!    healing at the maximum (C7).
//! 4. Validates the result with the pack's own validator, and writes it.
//! 5. Updates the creature's combatant when it reaches zero, or is healed from
//!    it (C8), in the same transaction.
//! 6. After the commit, records event 26 (the sheet moved) for a linked token
//!    or 14 (the token changed) for a copy, and 18 when a combatant changed.
//!
//! # Which record (ADR-102)
//!
//! A **linked** token's record is its actor's `world_actor_system_data` row,
//! and that row is what is locked and written. An **unlinked copy**'s record
//! is its own `tokens.system_data`, and the token row is locked instead; the
//! actor it was copied from, and every other copy of it, are left alone.

use uuid::Uuid;

// The tests declare hit points by hand (`use super::*`).
#[cfg(test)]
use crate::combat::manifest::SystemHitPoints;

/// The arithmetic — which way a change goes, what a creature's hit points
/// are, what damage and healing do to them, and reading and writing the
/// declared fields — is the shared rules' (`thunderforge_combat::hit_points`,
/// ADR-113), so the browser demo's goblin falls exactly as the server's does.
/// This module is the lock, the validation, the write and the announcement.
pub use thunderforge_combat::hit_points::{
    DOWNED_BY_GAME_MASTER, DOWNED_BY_HIT_POINTS, HitPointChangeKind, HitPoints, apply_to,
    read_hit_points, write_hit_points,
};

/// What a change did.
#[derive(Clone, Debug)]
pub struct HitPointChangeOutcome {
    pub token_id: Uuid,
    pub scene_id: Uuid,
    /// The actor whose sheet was written; `None` when a copy's own record was.
    pub actor_id: Option<Uuid>,
    pub world_id: Uuid,
    pub before: HitPoints,
    pub after: HitPoints,
    /// The combat whose combatants this change marked out or brought back.
    pub combat_changed: Option<Uuid>,
    /// The slot written, in `data_types` spelling (`resource_data`).
    pub data_type: String,
}

/// The system data column a slot names.
pub(crate) fn slot_column(
    row: &crate::models::ActorSystemData,
    key: &str,
) -> Option<serde_json::Value> {
    match key {
        "ability_data" => row.ability_data.clone(),
        "resource_data" => row.resource_data.clone(),
        "proficiency_data" => row.proficiency_data.clone(),
        "trait_data" => row.trait_data.clone(),
        "spell_data" => row.spell_data.clone(),
        _ => None,
    }
}

/// A transaction's failure: a sentence for the caller, whichever layer it
/// came from. Diesel needs `From<diesel::result::Error>` to roll back.
struct Refusal(String);

impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Refusal(message)
    }
}

/// Spec 109: the same, through sqlx.
#[path = "hit_points_pg.rs"]
mod pg;
pub use pg::*;

#[cfg(test)]
#[path = "hit_points_tests.rs"]
mod tests;
