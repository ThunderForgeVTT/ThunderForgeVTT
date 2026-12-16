//! An attack is aimed at something, and resolved on the server (spec 046 US1,
//! research R1, ADR-101).
//!
//! Before this, an attack was `rollDice` with a formula: a number returned to
//! the person who rolled it, aimed at nobody, compared with nothing, shown to
//! nobody else. `make_attack` is the whole of what an attack does, in the one
//! order the contract gives (contracts/fight.md §2):
//!
//! 1. **C10** — play in the world is not paused.
//! 2. **C2** — the caller controls the attacker (`combat::controllers`), or
//!    runs the world.
//! 3. **C1** — it is the attacker's turn, unless the attack is a reaction or
//!    the caller runs the world (`combat::turn`).
//! 4. The to-hit roll: the ability's or item's `ATTACK_ROLL` formula, rolled
//!    here with the dice crate and recorded as an ordinary roll record.
//! 5. The target's defence, as its pack declares it (`combat.defence`). A copy
//!    holds only hit points, so it reads its defence from the NPC it copies;
//!    a copy whose NPC is gone has none.
//! 6. The outcome: `no_target`, `no_defence`, `hit` (total ≥ defence) or
//!    `miss`. **C3**: reach, range and line of sight never refuse; they are
//!    measured from footprint to footprint into `distance` and `flags` by
//!    `combat::reach`, the same measurement `preview_attack` warns with.
//! 7. On a hit, the damage roll, in the same action.
//! 8. **C4** — a miss, or no target, offers nothing. **C5** — a hit offers its
//!    damage to whoever controls the target, pending; or, when auto-apply
//!    holds (research R15), applies it through `apply_hit_point_change` in the
//!    same transaction and records the offer as `applied`. Damage to a
//!    creature any player controls is always pending.
//! 9. Events 29 (each attack) and 30 (each offer), ids only, committed with
//!    everything else.
//!
//! A multiattack (FR-044) makes one row per named attack, in order, each
//! rolled on its own and each against its own target; the first part is the
//! parent the rest point at.
//!
//! What the attack is made with, and its parts, is `combat::weapon`. A lair's
//! action (`Attacker::Lair`) is `combat::lair`: steps 1 to 3 and the
//! measurement differ, because a lair has no body, and steps 4 to 9 are this
//! file's `record_attack`, shared.

use uuid::Uuid;

// Diesel stays only for `token_label`, which `graphql/speaker.rs` still
// calls on a Diesel connection (spec 109 T035).
use diesel::PgConnection;
use diesel::prelude::*;

use crate::schema::{tokens, world_actors};

use crate::combat::reach::{Measured, Reach};
use crate::combat::turn::TurnCheck;
use crate::combat::weapon::Part;
use crate::play_pause::gate::GateError;
use thunderforge_canvas_core::roll_facets::Advantage;

/// What an attack costs is the shared rules' (`thunderforge_combat::attack`,
/// ADR-113), as are what a hit is, what a damage roll offers, and when it is
/// applied without asking: the browser demo's attack decides as this one does.
pub use thunderforge_combat::attack::ActionCost;

/// Why a fight's rule refused. A sentence for a person, and a kind for the
/// callers that report a refusal as something other than an error (offline
/// replay).
#[derive(Clone, Debug, PartialEq)]
pub enum FightRefusal {
    /// C10.
    Paused(GateError),
    /// C1, with "It is <label>'s turn".
    NotYourTurn(String),
    /// C2.
    NotControlled,
    /// The attacker, target, ability or offer is not there.
    NotFound(String),
    /// Asked for something the rules cannot do, said why.
    Invalid(String),
    /// Something failed that is nobody's fault; retrying may help.
    Failed(String),
    /// Spec 048 FR-036a: a piece the world has not adopted.
    NotAdopted(crate::staged_content::guard::Unadopted),
}

/// C2's sentence.
pub const NOT_CONTROLLED: &str = "You do not control that creature";

impl FightRefusal {
    pub fn message(&self) -> String {
        match self {
            FightRefusal::Paused(_) => "Play in this world has been paused by an operator.".into(),
            FightRefusal::NotYourTurn(sentence) => sentence.clone(),
            FightRefusal::NotControlled => NOT_CONTROLLED.into(),
            FightRefusal::NotFound(sentence)
            | FightRefusal::Invalid(sentence)
            | FightRefusal::Failed(sentence) => sentence.clone(),
            FightRefusal::NotAdopted(_) => crate::staged_content::guard::NOT_ADOPTED.into(),
        }
    }
}

/// [`FightRefusal`] from a sqlx error (spec 109): the same sentence as a
/// Diesel failure gives.
impl From<sqlx::Error> for FightRefusal {
    fn from(error: sqlx::Error) -> Self {
        FightRefusal::Failed(format!("Failed to resolve the attack: {error}"))
    }
}

impl From<FightRefusal> for async_graphql::Error {
    fn from(refusal: FightRefusal) -> Self {
        match refusal {
            // The gate's own error, with its code, as every paused mutation.
            FightRefusal::Paused(gate) => gate.into(),
            FightRefusal::NotAdopted(piece) => piece.refusal(),
            other => async_graphql::Error::new(other.message()),
        }
    }
}

/// Who makes an attack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attacker {
    /// A creature on the board: its token.
    Token(Uuid),
    /// A lair in the running encounter (spec 046 US6): its combatant. By a
    /// Game Master only; see `combat::lair`.
    Lair(Uuid),
}

impl Default for Attacker {
    fn default() -> Self {
        Attacker::Token(Uuid::nil())
    }
}

/// What an attack is asked to be.
#[derive(Clone, Debug, Default)]
pub struct AttackRequest {
    pub attacker: Attacker,
    pub ability_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub target_token_id: Option<Uuid>,
    /// Per part of a multiattack; overrides `target_token_id` for that part.
    pub targets: Option<Vec<Uuid>>,
    pub action_cost: Option<ActionCost>,
    pub bindings: Vec<(String, f64)>,
    /// Spec 084: the attacker's choice for every part's to-hit.
    pub advantage: Advantage,
}

/// What `make_attack` wrote.
#[derive(Clone, Debug)]
pub struct MadeAttack {
    pub world_id: Uuid,
    pub scene_id: Uuid,
    /// In order: a multiattack's parent first.
    pub attack_ids: Vec<Uuid>,
    pub offer_ids: Vec<Uuid>,
}

/// Research R15, less the parts `make_attack` has already settled (a named
/// target that was hit): the effective setting is on, no player controls the
/// target, and the attack could see it or does not need to.
pub fn auto_apply_holds(
    effective_setting: bool,
    target_player_controllers: &[Uuid],
    flags: &[String],
    needs_line_of_sight: bool,
) -> bool {
    thunderforge_combat::attack::auto_apply_holds(
        effective_setting,
        !target_player_controllers.is_empty(),
        flags,
        needs_line_of_sight,
    )
}

/// What `previewAttack` answers: what `make_attack` would record, and whether
/// it would be refused for the turn. Writes nothing.
#[derive(Clone, Debug)]
pub struct AttackPreview {
    pub distance: Option<f64>,
    pub flags: Vec<String>,
    pub turn: TurnCheck,
    /// The first part's reach and ranges, and the unit they are in, so a
    /// warning can say "Out of reach: 20 ft, reach 5 ft".
    pub reach: Reach,
    pub unit_label: String,
}

/// The target of one part of a multiattack: its own, else the attack's.
pub(crate) fn target_of(request: &AttackRequest, index: usize) -> Option<Uuid> {
    request
        .targets
        .as_ref()
        .and_then(|targets| targets.get(index).copied())
        .or(request.target_token_id)
}

/// What an attack was decided with before anything is written: who made it,
/// with what, and where each part was measured.
pub(crate) struct Settled {
    pub world_id: Uuid,
    pub scene_id: Uuid,
    /// `None` for a lair, which has no body: nothing is spent from a budget.
    pub attacker_token_id: Option<Uuid>,
    /// `creature` or `lair` (`world_attacks.attacker_kind`).
    pub attacker_kind: &'static str,
    /// Spec 084: the sheet a to-hit is shaped by; `None` for a lair or a
    /// marker.
    pub attacker_actor_id: Option<Uuid>,
    pub attacker_label: String,
    pub parts: Vec<Part>,
    /// One per part.
    pub measured: Vec<Measured>,
    pub action_cost: ActionCost,
    pub legendary_cost: i32,
}

/// A token's name as the server knows it: its own label, else its actor's.
pub fn token_label(conn: &mut PgConnection, token_id: Uuid) -> QueryResult<String> {
    let (metadata, actor_id) = tokens::table
        .filter(tokens::token_id.eq(token_id))
        .select((tokens::metadata, tokens::actor_id))
        .first::<(Option<serde_json::Value>, Option<Uuid>)>(conn)?;
    if let Some(label) = crate::graphql::types_scene::written_label(metadata.as_ref()) {
        return Ok(label);
    }
    let actor_label = match actor_id {
        Some(actor_id) => world_actors::table
            .filter(world_actors::id.eq(actor_id))
            .select(world_actors::label)
            .first::<String>(conn)
            .optional()?,
        None => None,
    };
    Ok(actor_label
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| "Unnamed creature".to_string()))
}

#[path = "attack_pg.rs"]
mod pg;
pub use pg::{
    defence_of_pg, make_attack_pg, preview_attack_pg, scene_of_attack_pg, token_label_pg,
};
pub(crate) use pg::{record_attack_pg, roll_and_record_pg, targets_on_scene_pg};

#[cfg(test)]
#[path = "attack_tests.rs"]
mod tests;
