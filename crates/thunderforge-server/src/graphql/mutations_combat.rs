//! Play-view Combat: a persisted, shared initiative tracker.
//!
//! Shared is the requirement that shapes everything here — the GM and every
//! player must see the same turn order and the same active combatant, so
//! turn state is server-authoritative and every mutation broadcasts
//! `EVENT_CODE_COMBAT_CHANGED` on the existing `world_events` bus. Clients
//! refetch the (small, always-read-whole) combat on the nudge.
//!
//! Authorization: every mutation here is GM-only (`is_dm_of_world`),
//! matching how the rest of the app treats scene/encounter authoring.
//! Reading is open to any world member (`require_world_member`) — players
//! must see the tracker they are in.
//!
//! Ordering is defined in exactly one place, `sort_combatants`, and is a
//! total order: initiative descending, then `tiebreak` descending, then id.
//! That last id term is not decoration. Without a deterministic final key,
//! two combatants tied on both initiative and tiebreak could come back in
//! whatever order Postgres happened to return, and "next turn" would step
//! through a different sequence on the GM's screen than on a player's —
//! precisely the disagreement a shared tracker exists to prevent.

use async_graphql::{ComplexObject, Context, Error, InputObject, Result as GraphQLResult};
use chrono::Utc;
use diesel::PgConnection;
use diesel::prelude::*;
use uuid::Uuid;

use sqlx::PgConnection as SqlxConnection;

use crate::auth::world_membership::{is_dm_of_world, require_world_member_pg};
use crate::graphql::{app_state, authenticated_user};
use crate::models::{Combat, Combatant};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::schema::{world_combatants, world_combats};
use crate::state::AppState;
use crate::world_events::{EVENT_CODE_COMBAT_CHANGED, record_world_event, record_world_event_pg};

/// Spec 109: the sqlx twins of the helpers below.
#[path = "mutations_combat_pg.rs"]
mod pg;
pub(crate) use pg::*;

#[derive(async_graphql::SimpleObject, Debug, Clone)]
pub struct GraphQLCombatant {
    pub id: Uuid,
    pub combat_id: Uuid,
    pub actor_id: Option<Uuid>,
    pub token_id: Option<Uuid>,
    pub label: String,
    pub initiative: i32,
    pub tiebreak: i32,
    pub is_npc: bool,
    pub active: bool,
    /// Spec 046: why an inactive combatant is out — `HIT_POINTS` when its
    /// creature reached zero, `GAME_MASTER` when the tracker's Down was
    /// pressed, null when it is in the fight (or went out before this was
    /// recorded).
    pub downed_by: Option<DownedBy>,
    /// Spec 046 US5: what this combatant's turn affords and what it has
    /// spent, shown to every seat; null when the system declares no budget.
    /// Numbers only, so a combatant read as "Unknown" gives nothing away.
    pub budget: Option<crate::combat::budget::TurnBudget>,
    /// Spec 046 US6: a creature, or a lair (no token or actor, initiative
    /// count 20, losing ties, and no budget).
    pub kind: CombatantKind,
}

/// What a combatant is (`world_combatants.kind`).
#[derive(async_graphql::Enum, Copy, Clone, Debug, PartialEq, Eq)]
pub enum CombatantKind {
    Creature,
    Lair,
}

/// Why a combatant is out of the fight (spec 046 C8).
#[derive(async_graphql::Enum, Copy, Clone, Debug, PartialEq, Eq)]
pub enum DownedBy {
    HitPoints,
    GameMaster,
}

impl DownedBy {
    fn from_column(value: Option<&str>) -> Option<Self> {
        match value {
            Some(crate::combat::hit_points::DOWNED_BY_HIT_POINTS) => Some(DownedBy::HitPoints),
            Some(crate::combat::hit_points::DOWNED_BY_GAME_MASTER) => Some(DownedBy::GameMaster),
            _ => None,
        }
    }
}

impl From<Combatant> for GraphQLCombatant {
    fn from(row: Combatant) -> Self {
        GraphQLCombatant {
            id: row.id,
            combat_id: row.combat_id,
            actor_id: row.actor_id,
            token_id: row.token_id,
            label: row.label,
            initiative: row.initiative,
            tiebreak: row.tiebreak,
            is_npc: row.is_npc,
            active: row.active,
            downed_by: DownedBy::from_column(row.downed_by.as_deref()),
            budget: None,
            kind: if row.kind == crate::combat::records::KIND_LAIR {
                CombatantKind::Lair
            } else {
                CombatantKind::Creature
            },
        }
    }
}

#[derive(async_graphql::SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct GraphQLCombat {
    pub id: Uuid,
    pub world_id: Uuid,
    pub scene_id: Option<Uuid>,
    pub round: i32,
    pub active_combatant_id: Option<Uuid>,
    pub ended_at: Option<chrono::NaiveDateTime>,
    /// Already in turn order — clients render this as given and never
    /// re-sort, so there is one ordering rule in the system, not two.
    pub combatants: Vec<GraphQLCombatant>,
    /// Spec 046 FR-006: this encounter's auto-apply override; null uses the
    /// world's setting. Ends with the encounter.
    pub auto_apply: Option<bool>,
}

#[ComplexObject]
impl GraphQLCombat {
    /// Whether a hit on an NPC the Game Master runs is applied without an
    /// offer in this encounter: its override, else the world's setting.
    async fn effective_auto_apply(&self, ctx: &Context<'_>) -> GraphQLResult<bool> {
        if let Some(value) = self.auto_apply {
            return Ok(value);
        }
        let state = app_state(ctx)?;
        sqlx::query_scalar!(
            "SELECT auto_apply_npc_damage FROM worlds WHERE id = $1",
            self.world_id
        )
        .fetch_one(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to load world"))
    }

    /// What this ruleset calls a round, or `null` when it does not count them.
    ///
    /// Spec 031 FR-031: turn structure is the *system's* to determine and must
    /// not be imposed on rulesets that do not use it. A client renders this
    /// label beside `round` and shows nothing at all when it is absent, which
    /// is SC-011 — Blades in the Dark has no turn order, so it gets no counter.
    ///
    /// A computed field rather than a column on the row: it is a fact about
    /// the world's *system*, not about this combat, and stamping it at each of
    /// the nine places a combat is loaded would be nine chances to forget.
    async fn round_label(&self, ctx: &Context<'_>) -> GraphQLResult<Option<String>> {
        let state = app_state(ctx)?;

        let system_id = sqlx::query_scalar!(
            "SELECT game_system_id FROM worlds WHERE id = $1",
            self.world_id
        )
        .fetch_optional(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to load world"))?
        .flatten();

        // A world bound to no system is told nothing about rounds, for the
        // same reason a system that declares none is: the product does not
        // supply a structure nobody asked for.
        let Some(system_id) = system_id else {
            return Ok(None);
        };

        Ok(
            crate::turn_structure::for_system(&state.directories.systems_dir, &system_id)
                .round_label,
        )
    }
}

/// The single definition of turn order. See this module's doc comment for
/// why the trailing id comparison is load-bearing.
pub(crate) fn sort_combatants(combatants: &mut [Combatant]) {
    thunderforge_combat::order::sort_seats(combatants);
}

/// A combatant row, as turn order reads it. The order itself is the shared
/// rules' (`thunderforge_combat::order`, ADR-113), so the browser demo's
/// fight goes round in the same order as the server's.
impl thunderforge_combat::order::Seat for Combatant {
    type Id = Uuid;
    fn seat_id(&self) -> Uuid {
        self.id
    }
    fn initiative(&self) -> i32 {
        self.initiative
    }
    fn tiebreak(&self) -> i32 {
        self.tiebreak
    }
    fn is_active(&self) -> bool {
        self.active
    }
}

/// Index of the combatant that takes the turn after `active_id`.
///
/// Returns `(index, wrapped)` — `wrapped` is true when the turn passed the
/// end of the order, which is what increments the round. Skips inactive
/// (downed/removed) combatants. Returns `None` when nobody is eligible, so
/// a combat whose combatants are all inactive stops rather than spinning.
fn next_turn_index(ordered: &[Combatant], active_id: Option<Uuid>) -> Option<(usize, bool)> {
    // Where the walk round the ring starts, and why the top of the order acts
    // first in the first round (`start_combat` leaves `active_combatant_id`
    // NULL), is recorded on `thunderforge_combat::order::next_turn`.
    thunderforge_combat::order::next_turn(ordered, active_id)
}

/// What a combatant is called in the tracker for someone not permitted to read
/// its token's name.
pub(crate) const UNKNOWN_COMBATANT: &str = "Unknown";

/// Loads a combat plus its combatants, in turn order, as `user_id` may see it.
///
/// Playtest 2026-09-10 P7: a combatant's label is copied in when it joins, so
/// a token whose name the Game Master hid from players would otherwise have
/// that name printed in every player's tracker. For anyone who does not run
/// the world, such a combatant is `UNKNOWN_COMBATANT` instead.
///
/// Hidden is the one rule in `auth::npc_visibility` (owner decision
/// 2026-09-15): the token's own switch, and the creature it stands for being
/// one players may see. So a hidden NPC rolls into the tracker as "Unknown".
// Spec 109: the Diesel path, kept for `auth::npc_visibility_tests` until T035.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn load_combat(
    conn: &mut PgConnection,
    systems_dir: &str,
    combat: Combat,
    user_id: Uuid,
    is_admin: bool,
) -> Result<GraphQLCombat, String> {
    let mut combatants = world_combatants::table
        .filter(world_combatants::combat_id.eq(combat.id))
        .select(Combatant::as_select())
        .load::<Combatant>(conn)
        .map_err(|e| format!("Failed to load combatants: {e}"))?;

    sort_combatants(&mut combatants);
    let mut budgets =
        crate::combat::budget::budgets_for(conn, systems_dir, combat.world_id, &combatants)
            .map_err(|e| format!("Failed to load budgets: {e}"))?;

    let runs_the_world =
        crate::auth::world_membership::actor_in_world(conn, user_id, is_admin, combat.world_id)
            .runs_the_world();
    if !runs_the_world {
        let token_ids: Vec<Uuid> = combatants.iter().filter_map(|c| c.token_id).collect();
        let readable = crate::auth::npc_visibility::readable_token_names_sync(conn, &token_ids)
            .map_err(|e| format!("Failed to load token names: {e}"))?;
        for combatant in &mut combatants {
            if combatant.token_id.is_some_and(|id| !readable.contains(&id)) {
                combatant.label = UNKNOWN_COMBATANT.to_string();
            }
        }
    }

    Ok(GraphQLCombat {
        id: combat.id,
        world_id: combat.world_id,
        scene_id: combat.scene_id,
        round: combat.round,
        active_combatant_id: combat.active_combatant_id,
        ended_at: combat.ended_at,
        combatants: combatants
            .into_iter()
            .map(|row| {
                let budget = budgets.remove(&row.id);
                GraphQLCombatant {
                    budget,
                    ..GraphQLCombatant::from(row)
                }
            })
            .collect(),
        auto_apply: combat.auto_apply,
    })
}

/// Loads a combat by id and returns it with the world it belongs to, so
/// callers can authorize against the world without trusting a
/// client-supplied world id.
// Spec 109: the Diesel path, kept for `auth::npc_visibility_tests` until T035.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn combat_world(conn: &mut PgConnection, combat_id: Uuid) -> Result<Combat, String> {
    world_combats::table
        .filter(world_combats::id.eq(combat_id))
        .select(Combat::as_select())
        .first::<Combat>(conn)
        .map_err(|_| "Combat not found".to_string())
}

pub(crate) fn touch_and_broadcast(
    conn: &mut PgConnection,
    combat_id: Uuid,
    world_id: Uuid,
    user_id: Uuid,
) -> Result<(), String> {
    diesel::update(world_combats::table.filter(world_combats::id.eq(combat_id)))
        .set(world_combats::updated_at.eq(Utc::now().naive_utc()))
        .execute(conn)
        .map_err(|e| format!("Failed to touch combat: {e}"))?;

    let _ = record_world_event(
        conn,
        world_id,
        EVENT_CODE_COMBAT_CHANGED,
        Some(serde_json::json!({ "combatId": combat_id })),
        user_id,
    );
    Ok(())
}

// ============================================================================
// Inputs
// ============================================================================

#[derive(InputObject, Debug, Clone)]
pub struct StartCombatInput {
    pub world_id: Uuid,
    pub scene_id: Option<Uuid>,
}

#[derive(InputObject, Debug, Clone)]
pub struct AddCombatantInput {
    pub combat_id: Uuid,
    pub label: String,
    pub actor_id: Option<Uuid>,
    pub token_id: Option<Uuid>,
    pub initiative: Option<i32>,
    pub tiebreak: Option<i32>,
    pub is_npc: Option<bool>,
}

#[derive(InputObject, Debug, Clone)]
pub struct UpdateCombatantInput {
    pub combatant_id: Uuid,
    pub initiative: Option<i32>,
    pub tiebreak: Option<i32>,
    pub active: Option<bool>,
    pub label: Option<String>,
}

// ============================================================================
// Implementations
// ============================================================================

/// Starts a combat, or returns the world's already-running one.
///
/// Idempotent by design rather than erroring on a second call: the partial
/// unique index makes a duplicate a hard database error, and a GM
/// double-clicking "Start combat" should get the encounter they already
/// have, not a failure.
pub async fn start_combat_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: StartCombatInput,
) -> GraphQLResult<GraphQLCombat> {
    if !is_dm_of_world(state, user_id, is_admin, input.world_id).await? {
        return Err(Error::new("Only the GM may start combat"));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let world_id = input.world_id;
    let scene_id = input.scene_id;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    let systems_dir = &state.directories.systems_dir;

    let combat = async {
        if let Some(existing) = find_active_combat_pg(&mut conn, world_id).await? {
            return load_combat_pg(&mut conn, systems_dir, existing, user_id, is_admin).await;
        }

        let combat = sqlx::query_as!(
            Combat,
            "INSERT INTO world_combats (id, world_id, scene_id, created_by)
             VALUES ($1, $2, $3, $4)
             RETURNING id, world_id, scene_id, round, active_combatant_id, ended_at, created_by,
                       created_at, updated_at, auto_apply",
            Uuid::now_v7(),
            world_id,
            scene_id,
            user_id,
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| format!("Failed to start combat: {e}"))?;

        let _ = record_world_event_pg(
            &mut conn,
            world_id,
            EVENT_CODE_COMBAT_CHANGED,
            Some(serde_json::json!({ "combatId": combat.id })),
            user_id,
        )
        .await;

        load_combat_pg(&mut conn, systems_dir, combat, user_id, is_admin).await
    }
    .await
    .map_err(Error::new)?;

    Ok(combat)
}

pub async fn add_combatant_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: AddCombatantInput,
) -> GraphQLResult<GraphQLCombat> {
    let label = input.label.trim().to_string();
    if label.is_empty() {
        return Err(Error::new("Combatant needs a name"));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let combat_id = input.combat_id;

    // The world is read from the combat row, never taken from the client,
    // so the GM check below cannot be aimed at a world the combat is not in.
    let world_id = combat_world_pg(&mut conn, combat_id)
        .await
        .map_err(Error::new)?
        .world_id;

    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new("Only the GM may change combat"));
    }
    refuse_if_paused_pg(&mut conn, world_id).await?;

    let systems_dir = &state.directories.systems_dir;

    let combat = async {
        let combatant_id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_combatants
                 (id, combat_id, actor_id, token_id, label, initiative, tiebreak, is_npc)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            combatant_id,
            combat_id,
            input.actor_id,
            input.token_id,
            label,
            input.initiative.unwrap_or(0),
            input.tiebreak.unwrap_or(0),
            input.is_npc.unwrap_or(false),
        )
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("Failed to add combatant: {e}"))?;
        // Spec 046 US5, US6: a budget with each combatant, nothing spent, and
        // its legendary actions read from its sheet, full.
        crate::combat::legendary::create_budget_for_pg(
            &mut conn,
            systems_dir,
            world_id,
            combatant_id,
            input.token_id,
            input.actor_id,
            user_id,
        )
        .await
        .map_err(|e| format!("Failed to add combatant: {e}"))?;

        touch_and_broadcast_pg(&mut conn, combat_id, world_id, user_id).await?;

        let combat = combat_world_pg(&mut conn, combat_id).await?;
        load_combat_pg(&mut conn, systems_dir, combat, user_id, is_admin).await
    }
    .await
    .map_err(Error::new)?;

    Ok(combat)
}

/// The combat a combatant is in, for the resolvers that take a combatant.
async fn combat_of_combatant(
    conn: &mut SqlxConnection,
    combatant_id: Uuid,
) -> GraphQLResult<Combat> {
    let combat_id = sqlx::query_scalar!(
        "SELECT combat_id FROM world_combatants WHERE id = $1",
        combatant_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Combatant not found"))?;
    combat_world_pg(conn, combat_id).await.map_err(Error::new)
}

pub async fn update_combatant_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: UpdateCombatantInput,
) -> GraphQLResult<GraphQLCombat> {
    let combatant_id = input.combatant_id;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let combat = combat_of_combatant(&mut conn, combatant_id).await?;

    if !is_dm_of_world(state, user_id, is_admin, combat.world_id).await? {
        return Err(Error::new("Only the GM may change combat"));
    }

    let combat_id = combat.id;
    let world_id = combat.world_id;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    let systems_dir = &state.directories.systems_dir;

    let updated = async {
        let now = Utc::now().naive_utc();

        // Applied as individual statements rather than one tuple `set`
        // because each field is independently optional — a `None` must
        // leave the stored value alone, not overwrite it with a default.
        if let Some(initiative) = input.initiative {
            sqlx::query!(
                "UPDATE world_combatants SET initiative = $2, updated_at = $3 WHERE id = $1",
                combatant_id,
                initiative,
                now,
            )
            .execute(&mut *conn)
            .await
            .map_err(|e| format!("Failed to update initiative: {e}"))?;
        }
        if let Some(tiebreak) = input.tiebreak {
            sqlx::query!(
                "UPDATE world_combatants SET tiebreak = $2, updated_at = $3 WHERE id = $1",
                combatant_id,
                tiebreak,
                now,
            )
            .execute(&mut *conn)
            .await
            .map_err(|e| format!("Failed to update tiebreak: {e}"))?;
        }
        if let Some(active) = input.active {
            // Spec 046 C8: the tracker's Down is the Game Master's, and
            // healing never undoes it; Up clears whatever took it out.
            let downed_by = (!active).then_some(crate::combat::hit_points::DOWNED_BY_GAME_MASTER);
            sqlx::query!(
                "UPDATE world_combatants SET active = $2, downed_by = $3, updated_at = $4
                 WHERE id = $1",
                combatant_id,
                active,
                downed_by,
                now,
            )
            .execute(&mut *conn)
            .await
            .map_err(|e| format!("Failed to update active: {e}"))?;
        }
        if let Some(label) = input.label.as_ref() {
            let label = label.trim();
            if label.is_empty() {
                return Err("Combatant needs a name".to_string());
            }
            sqlx::query!(
                "UPDATE world_combatants SET label = $2, updated_at = $3 WHERE id = $1",
                combatant_id,
                label,
                now,
            )
            .execute(&mut *conn)
            .await
            .map_err(|e| format!("Failed to update label: {e}"))?;
        }

        touch_and_broadcast_pg(&mut conn, combat_id, world_id, user_id).await?;
        let combat = combat_world_pg(&mut conn, combat_id).await?;
        load_combat_pg(&mut conn, systems_dir, combat, user_id, is_admin).await
    }
    .await
    .map_err(Error::new)?;

    Ok(updated)
}

pub async fn remove_combatant_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    combatant_id: Uuid,
) -> GraphQLResult<GraphQLCombat> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let combat = combat_of_combatant(&mut conn, combatant_id).await?;

    if !is_dm_of_world(state, user_id, is_admin, combat.world_id).await? {
        return Err(Error::new("Only the GM may change combat"));
    }

    let combat_id = combat.id;
    let world_id = combat.world_id;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let was_active_turn = combat.active_combatant_id == Some(combatant_id);

    let systems_dir = &state.directories.systems_dir;

    let updated = async {
        // Hand the turn on *before* deleting when the combatant being
        // removed is the one currently acting. The FK is ON DELETE SET
        // NULL, so deleting first would silently drop the encounter back to
        // "no active turn" and the tracker would restart from the top of
        // the order on the GM's next click.
        if was_active_turn {
            let mut ordered = combatants_of_pg(&mut conn, combat_id)
                .await
                .map_err(|e| format!("Failed to load combatants: {e}"))?;
            sort_combatants(&mut ordered);

            let successor = next_turn_index(&ordered, Some(combatant_id))
                .map(|(idx, _)| ordered[idx].id)
                .filter(|id| *id != combatant_id);

            sqlx::query!(
                "UPDATE world_combats SET active_combatant_id = $2 WHERE id = $1",
                combat_id,
                successor,
            )
            .execute(&mut *conn)
            .await
            .map_err(|e| format!("Failed to hand off turn: {e}"))?;
            // Handing the turn on starts the successor's turn (FR-042).
            if let Some(successor) = successor {
                crate::combat::budget::start_turn_pg(&mut conn, successor, user_id)
                    .await
                    .map_err(|e| format!("Failed to hand off turn: {e}"))?;
            }
        }

        sqlx::query!("DELETE FROM world_combatants WHERE id = $1", combatant_id)
            .execute(&mut *conn)
            .await
            .map_err(|e| format!("Failed to remove combatant: {e}"))?;

        touch_and_broadcast_pg(&mut conn, combat_id, world_id, user_id).await?;
        let combat = combat_world_pg(&mut conn, combat_id).await?;
        load_combat_pg(&mut conn, systems_dir, combat, user_id, is_admin).await
    }
    .await
    .map_err(Error::new)?;

    Ok(updated)
}

pub async fn advance_turn_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    combat_id: Uuid,
) -> GraphQLResult<GraphQLCombat> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let combat = combat_world_pg(&mut conn, combat_id)
        .await
        .map_err(Error::new)?;

    if !is_dm_of_world(state, user_id, is_admin, combat.world_id).await? {
        return Err(Error::new("Only the GM may advance the turn"));
    }
    if combat.ended_at.is_some() {
        return Err(Error::new("This combat has already ended"));
    }

    let world_id = combat.world_id;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let active_id = combat.active_combatant_id;
    let round = combat.round;

    let systems_dir = &state.directories.systems_dir;

    let updated = async {
        let mut ordered = combatants_of_pg(&mut conn, combat_id)
            .await
            .map_err(|e| format!("Failed to load combatants: {e}"))?;
        sort_combatants(&mut ordered);

        let Some((idx, wrapped)) = next_turn_index(&ordered, active_id) else {
            return Err("No active combatants to advance to".to_string());
        };

        sqlx::query!(
            "UPDATE world_combats SET active_combatant_id = $2, round = $3 WHERE id = $1",
            combat_id,
            ordered[idx].id,
            if wrapped { round + 1 } else { round },
        )
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("Failed to advance turn: {e}"))?;
        // Spec 046 FR-041/FR-042: the new active combatant's action, bonus
        // action, reaction and movement come back. Nobody else's change.
        crate::combat::budget::start_turn_pg(&mut conn, ordered[idx].id, user_id)
            .await
            .map_err(|e| format!("Failed to advance turn: {e}"))?;

        touch_and_broadcast_pg(&mut conn, combat_id, world_id, user_id).await?;
        let combat = combat_world_pg(&mut conn, combat_id).await?;
        load_combat_pg(&mut conn, systems_dir, combat, user_id, is_admin).await
    }
    .await
    .map_err(Error::new)?;

    Ok(updated)
}

pub async fn end_combat_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    combat_id: Uuid,
) -> GraphQLResult<GraphQLCombat> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let combat = combat_world_pg(&mut conn, combat_id)
        .await
        .map_err(Error::new)?;

    if !is_dm_of_world(state, user_id, is_admin, combat.world_id).await? {
        return Err(Error::new("Only the GM may end combat"));
    }

    let world_id = combat.world_id;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    let systems_dir = &state.directories.systems_dir;

    let updated = async {
        sqlx::query!(
            "UPDATE world_combats SET ended_at = $2 WHERE id = $1",
            combat_id,
            Utc::now().naive_utc(),
        )
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("Failed to end combat: {e}"))?;

        touch_and_broadcast_pg(&mut conn, combat_id, world_id, user_id).await?;
        let combat = combat_world_pg(&mut conn, combat_id).await?;
        load_combat_pg(&mut conn, systems_dir, combat, user_id, is_admin).await
    }
    .await
    .map_err(Error::new)?;

    Ok(updated)
}

pub async fn active_combat_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<Option<GraphQLCombat>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let systems_dir = &state.directories.systems_dir;

    let combat = async {
        require_world_member_pg(&mut conn, user_id, world_id)
            .await
            .map_err(|_| "You are not a member of this world".to_string())?;

        match find_active_combat_pg(&mut conn, world_id).await? {
            None => Ok(None),
            Some(combat) => load_combat_pg(&mut conn, systems_dir, combat, user_id, is_admin)
                .await
                .map(Some),
        }
    }
    .await
    .map_err(Error::new)?;

    Ok(combat)
}

// ============================================================================
// GraphQL roots
// ============================================================================

#[derive(Default)]
pub struct CombatMutation;

#[async_graphql::Object]
impl CombatMutation {
    async fn start_combat(
        &self,
        ctx: &Context<'_>,
        input: StartCombatInput,
    ) -> GraphQLResult<GraphQLCombat> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        start_combat_impl(state, user.user_id, user.is_admin, input).await
    }

    async fn add_combatant(
        &self,
        ctx: &Context<'_>,
        input: AddCombatantInput,
    ) -> GraphQLResult<GraphQLCombat> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        add_combatant_impl(state, user.user_id, user.is_admin, input).await
    }

    async fn update_combatant(
        &self,
        ctx: &Context<'_>,
        input: UpdateCombatantInput,
    ) -> GraphQLResult<GraphQLCombat> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        update_combatant_impl(state, user.user_id, user.is_admin, input).await
    }

    async fn remove_combatant(
        &self,
        ctx: &Context<'_>,
        combatant_id: Uuid,
    ) -> GraphQLResult<GraphQLCombat> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        remove_combatant_impl(state, user.user_id, user.is_admin, combatant_id).await
    }

    async fn advance_turn(
        &self,
        ctx: &Context<'_>,
        combat_id: Uuid,
    ) -> GraphQLResult<GraphQLCombat> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        advance_turn_impl(state, user.user_id, user.is_admin, combat_id).await
    }

    async fn end_combat(&self, ctx: &Context<'_>, combat_id: Uuid) -> GraphQLResult<GraphQLCombat> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        end_combat_impl(state, user.user_id, user.is_admin, combat_id).await
    }
}

#[derive(Default)]
pub struct CombatQuery;

#[async_graphql::Object]
impl CombatQuery {
    /// This world's running combat, or null when none is in progress.
    async fn active_combat(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Option<GraphQLCombat>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        active_combat_impl(state, user.user_id, user.is_admin, world_id).await
    }
}

#[cfg(test)]
#[path = "mutations_combat_tests.rs"]
mod tests;
