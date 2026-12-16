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

use diesel::PgConnection;
use diesel::prelude::*;
use rand::Rng;
use thunderforge_combat::attack::{judge, roll};
use thunderforge_dice::{PlaceholderBindings, ResolutionKind, RollResolution};
use uuid::Uuid;

use crate::combat::attack_hit::{DamageShape, HitContext, roll_hit_damage, settle_hit};
use crate::combat::controllers::{may_act_for, token_control};
use crate::combat::hit_points::slot_column;
use crate::combat::manifest::{combat_for_system, slot_key};
use crate::combat::reach::{Measured, Reach, SceneMeasure};
use crate::combat::records::*;
use crate::combat::turn::{TurnCheck, running_combat, turn_check};
use crate::combat::weapon::{Part, find_weapon, parts_of};
use crate::graphql::mutations_roll::MAX_ROLL_LABEL;
use crate::models::NewRollRecord;
use crate::play_pause::gate::{GateError, refuse_if_paused};
use crate::rolls::facets::{RollMeta, shape_roll, sheet_of};
use crate::rolls::visibility::Visibility;
use crate::schema::{
    scenes, tokens, world_actor_system_data, world_actors, world_attacks, world_roll_records,
    worlds,
};
use crate::world_events::{
    EVENT_CODE_ATTACK_MADE, EVENT_CODE_ROLL_MADE, record_world_event, roll_event_payload,
};
use thunderforge_canvas_core::roll_facets::{Advantage, RollKind, ShapeInput};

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

impl From<diesel::result::Error> for FightRefusal {
    fn from(error: diesel::result::Error) -> Self {
        FightRefusal::Failed(format!("Failed to resolve the attack: {error}"))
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

/// The target's defence, as its pack declares it (research R3).
///
/// Read from the actor's sheet for a linked token, and for a copy too: a copy
/// holds a `resource_data`-shaped record of its hit points and nothing else
/// (ADR-102), so its armour is its NPC's. A copy of an NPC that is gone has no
/// defence, and nor has a marker with no actor.
pub fn defence_of(
    conn: &mut PgConnection,
    systems_dir: &str,
    world_system: Option<&str>,
    target_token_id: Uuid,
) -> QueryResult<Option<i32>> {
    let (actor_id, linked, system_data) = tokens::table
        .filter(tokens::token_id.eq(target_token_id))
        .select((tokens::actor_id, tokens::linked, tokens::system_data))
        .first::<(Option<Uuid>, bool, Option<serde_json::Value>)>(conn)?;

    let actor_system = match actor_id {
        Some(actor_id) => world_actors::table
            .filter(world_actors::id.eq(actor_id))
            .select(world_actors::game_system_id)
            .first::<Option<String>>(conn)
            .optional()?
            .flatten(),
        None => None,
    };
    let Some(system_id) = actor_system.or_else(|| world_system.map(str::to_string)) else {
        return Ok(None);
    };
    let Some(declared) = combat_for_system(systems_dir, &system_id).defence.clone() else {
        return Ok(None);
    };
    let key = slot_key(&declared.slot);
    let read = |slot: &serde_json::Value| {
        slot.get(&declared.field)
            .and_then(|v| v.as_i64())
            .map(|v| v.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
    };

    // A pack that keeps its defence among a creature's resources: a copy has
    // its own.
    if key == "resource_data" && !linked {
        return Ok(system_data.as_ref().and_then(read));
    }
    let Some(actor_id) = actor_id else {
        return Ok(None);
    };
    let row = world_actor_system_data::table
        .filter(world_actor_system_data::actor_id.eq(actor_id))
        .select(crate::models::ActorSystemData::as_select())
        .first::<crate::models::ActorSystemData>(conn)
        .optional()?;
    Ok(row
        .and_then(|row| slot_column(&row, &key))
        .as_ref()
        .and_then(read))
}

/// Roll a formula and keep it as a roll record, inside the caller's
/// transaction. The same record `rollDice` writes (ADR-044): an attack's rolls
/// are ordinary rolls, linked from the attack. Spec 081: and like every roll,
/// the table hears of it — in the open, since attacks stay public.
pub(crate) fn roll_and_record<R: Rng>(
    conn: &mut PgConnection,
    world_id: Uuid,
    user_id: Uuid,
    source: &str,
    label: &str,
    bindings: &PlaceholderBindings,
    meta: RollMeta,
    rng: &mut R,
) -> Result<(Uuid, RollResolution, f64), FightRefusal> {
    let (resolution, _) = roll(source, bindings, rng).map_err(FightRefusal::Invalid)?;
    let (kind, value) = match resolution.kind {
        ResolutionKind::Total(v) => ("total", v),
        ResolutionKind::SuccessCount(n) => ("success_count", n as f64),
    };
    let detail = serde_json::to_value(&resolution)
        .map_err(|_| FightRefusal::Failed("Failed to record the roll".to_string()))?;
    let mut record = NewRollRecord {
        bindings: if bindings.is_empty() {
            None
        } else {
            serde_json::to_value(bindings).ok()
        },
        visibility: Visibility::Everyone.as_str().to_string(),
        label: Some(label.chars().take(MAX_ROLL_LABEL).collect()),
        ..NewRollRecord::plain(
            world_id,
            user_id,
            resolution.formula.clone(),
            detail,
            kind,
            value,
        )
    };
    meta.write_to(&mut record);
    let id = diesel::insert_into(world_roll_records::table)
        .values(&record)
        .returning(world_roll_records::id)
        .get_result::<Uuid>(conn)?;
    record_world_event(
        conn,
        world_id,
        EVENT_CODE_ROLL_MADE,
        Some(roll_event_payload(id, Visibility::Everyone)),
        user_id,
    )
    .map_err(|_| FightRefusal::Failed("Failed to record the roll".to_string()))?;
    Ok((id, resolution, value))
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

/// Measure every part of an attack against its target, with the scene loaded
/// once. The one measurement `make_attack` records and `preview_attack` warns
/// with.
fn measure_parts(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    attacker: Uuid,
    parts: &[Part],
    target_for: impl Fn(usize) -> Option<Uuid>,
) -> QueryResult<(Vec<Measured>, String)> {
    let mut tokens_needed = vec![attacker];
    tokens_needed.extend((0..parts.len()).filter_map(&target_for));
    let needs_walls = parts.iter().any(|part| part.reach.needs_line_of_sight);
    let scene = SceneMeasure::load(conn, systems_dir, scene_id, &tokens_needed, needs_walls)?;
    let measured = parts
        .iter()
        .enumerate()
        .map(|(index, part)| scene.measure(attacker, target_for(index), &part.reach))
        .collect();
    Ok((measured, scene.unit_label().to_string()))
}

pub fn preview_attack(
    conn: &mut PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    request: &AttackRequest,
) -> Result<AttackPreview, FightRefusal> {
    let attacker_token_id = match request.attacker {
        Attacker::Token(token_id) => token_id,
        Attacker::Lair(combatant_id) => {
            return crate::combat::lair::preview_lair_action(conn, user_id, is_admin, combatant_id);
        }
    };
    let control = token_control(conn, attacker_token_id)?
        .ok_or_else(|| FightRefusal::NotFound("That creature is not on the board".to_string()))?;
    if crate::auth::world_membership::actor_in_world(conn, user_id, is_admin, control.world_id)
        .role
        .is_none()
        && !is_admin
    {
        return Err(FightRefusal::NotControlled);
    }
    let scene_id = tokens::table
        .filter(tokens::token_id.eq(attacker_token_id))
        .select(tokens::scene_id)
        .first::<Uuid>(conn)?;
    let turn = if request.action_cost == Some(ActionCost::Reaction) {
        TurnCheck {
            allowed: true,
            active_label: None,
        }
    } else {
        turn_check(conn, scene_id, attacker_token_id, user_id, is_admin)?
    };
    // The turn is answered whatever else happens: it is the one thing that
    // refuses, and a warning about reach must never stand in front of it.
    let mut preview = AttackPreview {
        distance: None,
        flags: Vec::new(),
        turn,
        reach: Reach::default(),
        unit_label: String::new(),
    };
    let runs_the_world =
        crate::auth::world_membership::actor_in_world(conn, user_id, is_admin, control.world_id)
            .runs_the_world();
    // Something `make_attack` would refuse as not there, or not an attack,
    // has nothing to measure; the attempt says why when it is made.
    let Ok(weapon) = find_weapon(
        conn,
        control.world_id,
        control.actor_id,
        runs_the_world,
        request.ability_id,
        request.item_id,
    ) else {
        return Ok(preview);
    };
    let Ok(parts) = parts_of(conn, control.world_id, &weapon) else {
        return Ok(preview);
    };
    let (measured, unit_label) = measure_parts(
        conn,
        systems_dir,
        scene_id,
        attacker_token_id,
        &parts,
        |index| target_of(request, index),
    )?;
    preview.distance = measured.first().and_then(|m| m.distance);
    for flag in measured.into_iter().flat_map(|m| m.flags) {
        if !preview.flags.contains(&flag) {
            preview.flags.push(flag);
        }
    }
    // C9, FR-051: warned, like reach, and made anyway.
    let cost = request.action_cost.unwrap_or_else(|| weapon.action_cost());
    let (attacker, dir, legendary) = (attacker_token_id, systems_dir, weapon.legendary_cost());
    for flag in
        crate::combat::budget::attack_would_flag(conn, dir, scene_id, attacker, cost, legendary)?
    {
        preview.flags.push(flag.to_string());
    }
    preview.reach = parts.first().map(|p| p.reach).unwrap_or_default();
    preview.unit_label = unit_label;
    Ok(preview)
}

/// The target of one part of a multiattack: its own, else the attack's.
pub(crate) fn target_of(request: &AttackRequest, index: usize) -> Option<Uuid> {
    request
        .targets
        .as_ref()
        .and_then(|targets| targets.get(index).copied())
        .or(request.target_token_id)
}

/// Make an attack. See the module documentation for the order of its rules.
/// A lair's action is `combat::lair`'s.
pub fn make_attack<R: Rng>(
    conn: &mut PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    request: &AttackRequest,
    rng: &mut R,
) -> Result<MadeAttack, FightRefusal> {
    let attacker_token_id = match request.attacker {
        Attacker::Token(token_id) => token_id,
        Attacker::Lair(combatant_id) => {
            return crate::combat::lair::make_lair_action(
                conn,
                systems_dir,
                user_id,
                is_admin,
                combatant_id,
                request,
                rng,
            );
        }
    };
    let control = token_control(conn, attacker_token_id)?
        .ok_or_else(|| FightRefusal::NotFound("That creature is not on the board".to_string()))?;
    let world_id = control.world_id;

    // C10.
    refuse_if_paused(conn, world_id).map_err(FightRefusal::Paused)?;

    // C2.
    if !may_act_for(conn, user_id, is_admin, &control)? {
        return Err(FightRefusal::NotControlled);
    }
    let runs_the_world =
        crate::auth::world_membership::actor_in_world(conn, user_id, is_admin, world_id)
            .runs_the_world();

    let scene_id = tokens::table
        .filter(tokens::token_id.eq(attacker_token_id))
        .select(tokens::scene_id)
        .first::<Uuid>(conn)?;

    let weapon = find_weapon(
        conn,
        world_id,
        control.actor_id,
        runs_the_world,
        request.ability_id,
        request.item_id,
    )?;
    let action_cost = request.action_cost.unwrap_or_else(|| weapon.action_cost());

    // C1. A reaction is taken between turns; a Game Master is never held.
    if action_cost != ActionCost::Reaction {
        let check = turn_check(conn, scene_id, attacker_token_id, user_id, is_admin)?;
        if let Some(sentence) = check.refusal() {
            return Err(FightRefusal::NotYourTurn(sentence));
        }
    }

    let parts = parts_of(conn, world_id, &weapon)?;
    targets_on_scene(conn, request, parts.len(), scene_id)?;

    let attacker_label = token_label(conn, attacker_token_id)?;
    // Reach, range and line of sight: flags, never refusals (C3). Measured
    // before anything is written, where each creature stands now.
    let (measured, _) = measure_parts(
        conn,
        systems_dir,
        scene_id,
        attacker_token_id,
        &parts,
        |index| target_of(request, index),
    )?;

    record_attack(
        conn,
        systems_dir,
        user_id,
        request,
        Settled {
            world_id,
            scene_id,
            attacker_token_id: Some(attacker_token_id),
            attacker_kind: KIND_CREATURE,
            attacker_actor_id: control.actor_id,
            attacker_label,
            measured,
            action_cost,
            legendary_cost: weapon.legendary_cost(),
            parts,
        },
        rng,
    )
}

/// Every target is on this scene, checked before anything is rolled.
pub(crate) fn targets_on_scene(
    conn: &mut PgConnection,
    request: &AttackRequest,
    parts: usize,
    scene_id: Uuid,
) -> Result<(), FightRefusal> {
    for index in 0..parts {
        if let Some(target) = target_of(request, index) {
            let on_scene = tokens::table
                .filter(tokens::token_id.eq(target))
                .select(tokens::scene_id)
                .first::<Uuid>(conn)
                .optional()?;
            if on_scene != Some(scene_id) {
                return Err(FightRefusal::NotFound(
                    "That target is not on this scene".to_string(),
                ));
            }
        }
    }
    Ok(())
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

/// Roll, judge, record and offer, in one transaction: steps 4 to 9 of the
/// module documentation, for a creature's attack and a lair's action alike.
pub(crate) fn record_attack<R: Rng>(
    conn: &mut PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    request: &AttackRequest,
    settled: Settled,
    rng: &mut R,
) -> Result<MadeAttack, FightRefusal> {
    let Settled {
        world_id,
        scene_id,
        attacker_token_id,
        attacker_kind,
        attacker_actor_id,
        attacker_label,
        parts,
        measured,
        action_cost,
        legendary_cost,
    } = settled;
    let target_for = |index: usize| target_of(request, index);
    let bindings: PlaceholderBindings = request.bindings.iter().cloned().collect();

    conn.transaction::<MadeAttack, FightRefusal, _>(|conn| {
        let world_system = worlds::table
            .filter(worlds::id.eq(world_id))
            .select((worlds::game_system_id, worlds::auto_apply_npc_damage))
            .first::<(Option<String>, bool)>(conn)?;
        let (world_system, world_auto_apply) = world_system;
        let combat = running_combat(conn, world_id, scene_id)?;
        let effective_auto_apply = combat
            .and_then(|(_, override_)| override_)
            .unwrap_or(world_auto_apply);
        // C9: one spend for the whole attack, every part of a multiattack
        // included (FR-044); an overspend, or a legendary action on the
        // creature's own turn, flags each part and refuses nothing.
        let spend_flags = match attacker_token_id {
            Some(attacker) => crate::combat::budget::spend_for_attack(
                conn,
                systems_dir,
                scene_id,
                attacker,
                action_cost,
                legendary_cost,
                user_id,
            )?,
            None => Vec::new(),
        };
        let mut made = MadeAttack {
            world_id,
            scene_id,
            attack_ids: Vec::new(),
            offer_ids: Vec::new(),
        };
        let now = chrono::Utc::now().naive_utc();
        // Spec 084: each to-hit is shaped by the attacker's sheet.
        let system_id = world_system.clone().unwrap_or_default();
        let trait_data = match attacker_actor_id {
            Some(actor_id) => sheet_of(conn, actor_id)?,
            None => serde_json::Value::Null,
        };
        let meta = |roll_kind, facets| RollMeta {
            actor_id: attacker_actor_id,
            roll_kind: Some(roll_kind),
            facets,
            ..RollMeta::default()
        };

        for (index, part) in parts.iter().enumerate() {
            let target = target_for(index);
            let shaped = shape_roll(
                &system_id,
                ShapeInput {
                    kind: RollKind::ToHit,
                    formula: &part.to_hit,
                    trait_data: &trait_data,
                    advantage: request.advantage,
                    melee: false,
                    item_properties: &[],
                },
            )
            .map_err(FightRefusal::Invalid)?;
            let (to_hit_roll_id, _, total) = roll_and_record(
                conn,
                world_id,
                user_id,
                &shaped.formula,
                &part.name,
                &bindings,
                meta(RollKind::ToHit, shaped.facets),
                rng,
            )?;

            let defence = match target {
                Some(target) => defence_of(conn, systems_dir, world_system.as_deref(), target)?,
                None => None,
            };
            let outcome = judge(target.is_some(), defence, total);
            let Measured {
                distance,
                mut flags,
            } = measured[index].clone();
            flags.extend(spend_flags.iter().map(|flag| flag.to_string()));

            let damage = if outcome == OUTCOME_HIT {
                let melee = thunderforge_combat::reach::is_melee(distance, &part.reach);
                let shape = DamageShape {
                    system_id: &system_id,
                    trait_data: &trait_data,
                    melee,
                };
                let meta = meta(RollKind::Damage, Vec::new());
                roll_hit_damage(conn, world_id, user_id, part, &bindings, shape, meta, rng)?
            } else {
                None
            };

            let attack_id = Uuid::now_v7();
            let target_label = match target {
                Some(target) => Some(token_label(conn, target)?),
                None => None,
            };
            diesel::insert_into(world_attacks::table)
                .values(&AttackRecord {
                    id: attack_id,
                    world_id,
                    scene_id,
                    combat_id: combat.map(|(id, _)| id),
                    attacker_token_id,
                    target_token_id: target,
                    attacker_label: attacker_label.clone(),
                    target_label,
                    ability_id: part.ability_id,
                    item_id: part.item_id,
                    ability_name: part.name.clone(),
                    multiattack_of: made.attack_ids.first().copied(),
                    to_hit_roll_id: Some(to_hit_roll_id),
                    damage_roll_id: damage.as_ref().map(|(id, _, _)| *id),
                    defence,
                    outcome: outcome.to_string(),
                    distance,
                    flags: flags.iter().cloned().map(Some).collect(),
                    action_cost: action_cost.as_db_str().to_string(),
                    created_by: user_id,
                    updated_by: user_id,
                    created_at: now,
                    updated_at: now,
                    attacker_kind: attacker_kind.to_string(),
                    reroll_of: None,
                })
                .execute(conn)?;
            made.attack_ids.push(attack_id);
            let _ = record_world_event(
                conn,
                world_id,
                EVENT_CODE_ATTACK_MADE,
                Some(serde_json::json!({ "attackId": attack_id })),
                user_id,
            );

            // C4: a miss, no target, or nothing to take offers nothing.
            let (Some(target), Some((_, _, amount))) = (target, damage) else {
                continue;
            };
            let hit = HitContext {
                world_id,
                scene_id,
                world_system: world_system.as_deref(),
                auto_apply: effective_auto_apply,
                now,
            };
            if let Some(offer_id) = settle_hit(
                conn,
                systems_dir,
                user_id,
                &hit,
                part,
                target,
                attack_id,
                amount,
                &flags,
            )? {
                made.offer_ids.push(offer_id);
            }
        }

        Ok(made)
    })
}

/// The scene an attack belongs to, for a caller holding only its id.
pub fn scene_of_attack(
    conn: &mut PgConnection,
    attack_id: Uuid,
) -> QueryResult<Option<(Uuid, Uuid)>> {
    world_attacks::table
        .inner_join(scenes::table.on(scenes::scene_id.eq(world_attacks::scene_id)))
        .filter(world_attacks::id.eq(attack_id))
        .select((world_attacks::world_id, world_attacks::scene_id))
        .first::<(Uuid, Uuid)>(conn)
        .optional()
}

/// Spec 109: the sqlx path of everything above, beside the Diesel one until
/// that goes (T035).
#[path = "attack_pg.rs"]
mod pg;
pub use pg::{
    defence_of_pg, make_attack_pg, preview_attack_pg, scene_of_attack_pg, token_label_pg,
};
pub(crate) use pg::{record_attack_pg, roll_and_record_pg, targets_on_scene_pg};

#[cfg(test)]
#[path = "attack_tests.rs"]
mod tests;
