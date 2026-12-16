//! What a creature has spent of its turn (spec 046 US5, FR-040–FR-045,
//! research R13, contract C9).
//!
//! A turn affords what the pack's `turnStructure.budget` says (5e: an action,
//! a bonus action, a reaction, and movement up to its `walk` speed). This is
//! where each is spent and where it comes back.
//!
//! # Shown, never refused (decision 2, C9)
//!
//! Nothing here returns a refusal. An attack made with the action already
//! gone is recorded, `spent` goes past `allowed`, `remaining` goes negative,
//! and the attack is flagged `overspent`. A table that lets somebody overspend
//! and a Game Master who calls it a debt are the game being played.
//!
//! # When a budget comes back
//!
//! At the start of its owner's turn, and only then: `advanceTurn` (and a
//! removal that hands the turn on) resets the **new** active combatant's
//! action, bonus action, reaction and movement. Nobody else's budget changes,
//! so a reaction spent on somebody else's turn stays spent until its owner's
//! own turn begins (FR-041). Its legendary actions refill then too (FR-052).
//!
//! # A lair has no budget
//!
//! A lair (`kind = 'lair'`) is not a creature: it has no speed, no action to
//! spend and no legendary pool, and its actions are the Game Master's. The
//! tracker is given `budget: null` for it, the same answer as a system that
//! declares no budget, so no seat reads "Move 0/0 ft" beside a lair.
//!
//! # What spends
//!
//! - **An attack** spends one of the line its `action_cost` names. A
//!   multiattack is one attack for this purpose: one action, however many
//!   parts (FR-044). `free` spends nothing; `legendary` spends the ability's
//!   `legendary_cost` from the creature's legendary pool (see
//!   `combat::legendary`), and is flagged `legendary_on_own_turn` when taken on
//!   the creature's own turn.
//! - **A move** spends its cost in the system's units, for a token that is a
//!   combatant in a running combat in its scene, whoever moved it — a Game
//!   Master dragging a creature moves that creature, and it is shown against
//!   the creature. Every path that commits a move spends: `moveOwnToken`,
//!   `updateToken` and an offline move replayed by `reconcileQueuedChanges`.
//!
//! # What a move costs
//!
//! Counted from the steps the move actually takes, in cells, times the
//! system's `unitsPerCell` (research R13):
//!
//! - **A route** (`moveOwnToken`'s `path`): the token's position, then each
//!   point of the route, then the destination, and each step between two of
//!   them costs the cells the token's **footprint** moves by — on squares the
//!   Chebyshev shift of the block it covers (5-5-5, as reach counts), on hexes
//!   the axial distance, on a gridless scene the straight-line length in
//!   cells. A Large token's route runs vertex to vertex, and its block moves
//!   one square per square stepped, exactly as a Medium one's does.
//! - **A drag, or anything else with no route** (`updateToken`, an offline
//!   move): one step, from where the token was to where it is put — the
//!   footprint's displacement, not the distance between the two footprints
//!   (which is zero when they overlap).
//!
//! The steps go through `movement_budget::cost_path` one open-ground cell at a
//! time, so difficult terrain has one place to arrive when a scene can say
//! where it is. On a gridless scene a step is its length in cells.
//!
//! # Every seat sees it
//!
//! A budget is numbers and nothing else: no label, no token, no actor. It
//! rides the combatant it belongs to, so a combatant a player reads as
//! "Unknown" shows its budget under "Unknown" and gives nothing else away.
//! Budgets travel with the combat refetch (event 18), never a per-token fan-out.

use thunderforge_combat::budget::Spent;
use uuid::Uuid;

use crate::combat::manifest::SystemTurnBudget;
// The tests build combatants by hand (`use super::*`).
#[cfg(test)]
use crate::models::Combatant;

#[cfg(test)]
use thunderforge_canvas_core::{
    grid::{GridKind, GridSpec},
    measure::GridUnits,
};

/// One combatant's row: what it has spent this turn.
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetRow {
    pub combatant_id: Uuid,
    pub action_spent: i32,
    pub bonus_action_spent: i32,
    pub reaction_spent: i32,
    pub movement_spent: f64,
    pub legendary_per_round: Option<i32>,
    pub legendary_remaining: Option<i32>,
}

impl BudgetRow {
    /// Nothing spent: a combatant whose row is not there yet reads as this.
    pub fn fresh(combatant_id: Uuid) -> Self {
        BudgetRow {
            combatant_id,
            action_spent: 0,
            bonus_action_spent: 0,
            reaction_spent: 0,
            movement_spent: 0.0,
            legendary_per_round: None,
            legendary_remaining: None,
        }
    }
}

/// What a turn affords and has spent, and what a spend does to it, are the
/// shared rules' (`thunderforge_combat::budget`, ADR-113): the browser demo
/// keeps the same lines. This module keeps the row.
pub use thunderforge_combat::budget::{BudgetLine, Spend, TurnBudget, move_cost, step_cells};

/// A row resolved against the pack's allowances and the creature's speed
/// (pure).
pub fn resolve(declared: &SystemTurnBudget, speed: f64, row: &BudgetRow, unit: &str) -> TurnBudget {
    thunderforge_combat::budget::resolve(declared, speed, &row.spent(), unit)
}

impl BudgetRow {
    /// What the row says was spent, without its key.
    pub fn spent(&self) -> Spent {
        Spent {
            action_spent: self.action_spent,
            bonus_action_spent: self.bonus_action_spent,
            reaction_spent: self.reaction_spent,
            movement_spent: self.movement_spent,
            legendary_per_round: self.legendary_per_round,
            legendary_remaining: self.legendary_remaining,
        }
    }
}

/// The budget's reads and writes.
#[path = "budget_pg.rs"]
mod pg;
pub use pg::*;

#[cfg(test)]
#[path = "budget_tests.rs"]
mod tests;
