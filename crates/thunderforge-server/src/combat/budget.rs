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

use std::collections::HashMap;

use thunderforge_canvas_core::movement_budget::speeds_from;
use thunderforge_combat::budget::Spent;
use uuid::Uuid;

// Diesel stays only for `budgets_for` (and what it reads through), which the
// Diesel `load_combat` that `auth/npc_visibility_tests.rs` (group 1 of spec
// 109 T030) still calls needs; pass 2 removes it.
use diesel::PgConnection;
use diesel::prelude::*;

use crate::combat::manifest::{SystemTurnBudget, turn_budget_for_system};
use crate::combat::records::KIND_LAIR;
// The tests build grids and units by hand (`use super::*`).
use crate::models::{ActorSystemData, Combatant};
use crate::schema::{tokens, world_actor_system_data, world_combatant_budgets, worlds};

/// The world's system, if it has one.
pub(crate) fn world_system(conn: &mut PgConnection, world_id: Uuid) -> QueryResult<Option<String>> {
    Ok(worlds::table
        .filter(worlds::id.eq(world_id))
        .select(worlds::game_system_id)
        .first::<Option<String>>(conn)
        .optional()?
        .flatten())
}

/// Each combatant's speed for the budget's movement type, in system units:
/// read from its creature's sheet — the token's actor (a copy reads its NPC's),
/// else the combatant's own actor — through the pack's `movement` block, whose
/// declared default stands in for a sheet that says nothing.
fn speeds_for(
    conn: &mut PgConnection,
    systems_dir: &str,
    system_id: &str,
    speed_kind: &str,
    combatants: &[Combatant],
) -> QueryResult<HashMap<Uuid, f64>> {
    let declarations = crate::attributes::movement_declarations_for_system(systems_dir, system_id);
    let token_ids: Vec<Uuid> = combatants.iter().filter_map(|c| c.token_id).collect();
    let token_actors: HashMap<Uuid, Option<Uuid>> = if token_ids.is_empty() {
        HashMap::new()
    } else {
        tokens::table
            .filter(tokens::token_id.eq_any(&token_ids))
            .select((tokens::token_id, tokens::actor_id))
            .load::<(Uuid, Option<Uuid>)>(conn)?
            .into_iter()
            .collect()
    };
    let actor_of = |c: &Combatant| match c.token_id {
        Some(token) => token_actors.get(&token).copied().flatten().or(c.actor_id),
        None => c.actor_id,
    };
    let actor_ids: Vec<Uuid> = combatants.iter().filter_map(actor_of).collect();
    let sheets: Vec<ActorSystemData> = if actor_ids.is_empty() {
        Vec::new()
    } else {
        world_actor_system_data::table
            .filter(world_actor_system_data::actor_id.eq_any(&actor_ids))
            .select(ActorSystemData::as_select())
            .load(conn)?
    };
    let empty = serde_json::json!({});
    Ok(combatants
        .iter()
        .map(|c| {
            let sheet = actor_of(c).and_then(|actor| {
                sheets
                    .iter()
                    .filter(|row| row.actor_id == actor)
                    .max_by_key(|row| row.game_system_id == system_id)
            });
            let ability_data = sheet
                .and_then(|row| row.ability_data.as_ref())
                .unwrap_or(&empty);
            let speed = speeds_from(ability_data, &declarations)
                .get(speed_kind)
                .unwrap_or(0.0);
            (c.id, speed as f64)
        })
        .collect())
}

/// Every combatant's budget, resolved, for the tracker. Empty when the
/// world's system declares no budget: a ruleset without a turn economy is not
/// given one (FR-031's rule for rounds, again).
pub fn budgets_for(
    conn: &mut PgConnection,
    systems_dir: &str,
    world_id: Uuid,
    combatants: &[Combatant],
) -> QueryResult<HashMap<Uuid, TurnBudget>> {
    let Some(system_id) = world_system(conn, world_id)? else {
        return Ok(HashMap::new());
    };
    let Some(declared) = turn_budget_for_system(systems_dir, &system_id) else {
        return Ok(HashMap::new());
    };
    // A lair is not a creature and has no budget (module documentation).
    let combatants: Vec<Combatant> = combatants
        .iter()
        .filter(|c| c.kind != KIND_LAIR)
        .cloned()
        .collect();
    let combatants = combatants.as_slice();
    if combatants.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<Uuid> = combatants.iter().map(|c| c.id).collect();
    let rows: HashMap<Uuid, BudgetRow> = world_combatant_budgets::table
        .filter(world_combatant_budgets::combatant_id.eq_any(&ids))
        .select(BudgetRow::as_select())
        .load::<BudgetRow>(conn)?
        .into_iter()
        .map(|row| (row.combatant_id, row))
        .collect();
    let unit = crate::vision_profiles::vision_declaration_for_system(systems_dir, &system_id)
        .grid_units()
        .label;
    let speeds = match declared.movement.as_ref() {
        Some(movement) => speeds_for(conn, systems_dir, &system_id, &movement.speed, combatants)?,
        None => HashMap::new(),
    };
    Ok(combatants
        .iter()
        .map(|c| {
            let row = rows
                .get(&c.id)
                .cloned()
                .unwrap_or_else(|| BudgetRow::fresh(c.id));
            let speed = speeds.get(&c.id).copied().unwrap_or(0.0);
            (c.id, resolve(&declared, speed, &row, &unit))
        })
        .collect())
}

#[cfg(test)]
use thunderforge_canvas_core::{
    grid::{GridKind, GridSpec},
    measure::GridUnits,
};

/// One combatant's row: what it has spent this turn. Diesel reads it only
/// for `budgets_for` (see the note on the Diesel imports).
#[derive(Queryable, Selectable, Debug, Clone, PartialEq)]
#[diesel(table_name = world_combatant_budgets)]
#[diesel(check_for_backend(diesel::pg::Pg))]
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

/// Spec 109: the same, through sqlx.
#[path = "budget_pg.rs"]
mod pg;
pub use pg::*;

#[cfg(test)]
#[path = "budget_tests.rs"]
mod tests;
