//! Spec 036 US3b: `rollCheck` — a check rolled from a character sheet is the
//! *system's* check, resolved here.
//!
//! See `specs/036-concurrent-client-sessions/contracts/system-checks.md`.
//!
//! # What this module is, in one sentence
//!
//! A lookup and a substitution in front of `rollDice`.
//!
//! It resolves nothing about dice, decides nothing about outcomes, and owns no
//! randomness. It takes the check a system declared, replaces the formula's
//! placeholders with numbers read off the actor, and hands the finished
//! formula to [`crate::graphql::mutations_roll::roll_dice_impl`] — the one
//! path ADR-044 permits to produce a result. That is what makes FR-036 true by
//! construction rather than by comparison: a check rolled from a sheet is not
//! *like* a roll made at the table, it is the same call with the same record.
//!
//! # Why the input has no formula field
//!
//! `RollDiceInput` was written so a client-supplied *outcome* is structurally
//! impossible (FR-001/FR-002 of spec 014). The same argument applies one level
//! up: a client that can name a formula is a client that has decided what the
//! check is, and the sheet is not entitled to that. So this mutation takes
//! three arguments — a world, an actor and a check id — and there is no
//! argument by which a caller could smuggle in dice, a value, or a verdict.
//! An unknown `checkId` is refused; it is never handed to the parser.
//!
//! # Why the permission check is the ordinary one
//!
//! A sheet window is a surface, not a capability. Rolling a check against an
//! actor's numbers is an action on that actor and requires exactly what any
//! other action on it requires, through the same
//! `auth::actor_permissions::require_actor_permission`. Nothing here has its
//! own idea of who may do what.

use crate::mcp::directive::mcp;
use async_graphql::{Context, Error, Result as GraphQLResult, SimpleObject};
use rand::SeedableRng;
use uuid::Uuid;

use crate::auth::actor_permissions::require_actor_permission;
use crate::declared_values::{ActorSlots, declared_values_for_actor};
use crate::graphql::mutations_roll::{
    PlaceholderBindingInput, RollDiceInput, kept_dice, roll_and_settle_pg, roll_value,
};
use crate::graphql::types::{ActorPermissionLevel, GraphQLAdvantage, GraphQLRollResolution};
use crate::graphql::{app_state, authenticated_user};
use crate::play_pause::gate::refuse_world_if_paused;
use crate::rolls::facets::{NO_ADVANTAGE, RollMeta, RollSource, facets_for, shape_roll};
use crate::state::AppState;
use crate::world_system_settings;
use thunderforge_canvas_core::roll_facets::{Advantage, RollKind, ShapeInput};
use thunderforge_canvas_core::system_contribution::{
    AdjudicatorFn, RollFacts, RollOutcome, contribution_for,
};
use thunderforge_canvas_core::system_rules::{
    CheckBinding, CheckDeclaration, DeclaredValues, checks_from_manifest,
};
use thunderforge_dice::RollResolution;
use thunderforge_pack_system_spec::settings::SystemSetting;

/// What a sheet is told about a check: enough to draw a button, and no more.
///
/// Deliberately not the formula and not the bindings. Those are in the pack's
/// manifest and no secret, but publishing them *through this API* would invite
/// a client to compute the roll it is about to ask for, and then to notice
/// that it need not ask.
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLSystemCheck {
    /// The id to pass back to `rollCheck`.
    pub id: String,
    /// What a person is shown.
    pub label: String,
    /// The set it belongs to — a sheet groups by this and does not read it.
    pub group: Option<String>,
}

impl From<&CheckDeclaration> for GraphQLSystemCheck {
    fn from(check: &CheckDeclaration) -> Self {
        Self {
            id: check.id.clone(),
            label: check.label.clone(),
            group: check.group.clone(),
        }
    }
}

/// The checks a system declares, read from its own pack.
///
/// An absent or unreadable manifest yields none, the same answer
/// `attribute_declarations_for_system` gives and for the same reason: a system
/// that declares no check has none, and there is nothing sensible to invent.
pub fn checks_for_system(systems_dir: &str, system_id: &str) -> Vec<CheckDeclaration> {
    let path = std::path::Path::new(systems_dir)
        .join(system_id)
        .join("system.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    checks_from_manifest(&manifest)
}

/// The numbers a check's formula needs, read off one actor.
///
/// Split out from the database work so the substitution itself is testable
/// without one — the property this whole feature rests on is "the server chose
/// these numbers", and that is worth asserting directly.
///
/// # Why a missing value refuses instead of defaulting
///
/// Because zero is a statement. `DeclaredValues::integer` already draws this
/// line for the same reason: a character with no Strength recorded has not got
/// a Strength of nought, and rolling `1d20 + 0` on their behalf would report a
/// number the sheet never claimed. The refusal names the identifier so a Game
/// Master can see which square of the sheet is empty.
pub fn bindings_for_check(
    check: &CheckDeclaration,
    values: &DeclaredValues,
) -> Result<Vec<PlaceholderBindingInput>, String> {
    let mut out = Vec::new();
    for (placeholder, binding) in &check.bindings {
        let CheckBinding::Value { id } = binding;
        let value = values
            .get(id)
            .ok_or_else(|| format!("This character has no value for '{id}' to check against"))?;
        let number = numeric(&value.value).ok_or_else(|| {
            format!("'{id}' is not a number this character can be checked against")
        })?;
        out.push(PlaceholderBindingInput {
            name: placeholder.clone(),
            value: number,
        });
    }
    Ok(out)
}

/// A declared value as a number, when it is one.
///
/// Leans on `as_integer` — which already knows a pool's number is its current
/// value and a state set has none — and then accepts a genuinely fractional
/// number, which `as_integer` refuses because rounding a score would invent
/// precision. A formula is arithmetic and has no such problem.
fn numeric(value: &thunderforge_canvas_core::system_rules::DeclaredValueKind) -> Option<f64> {
    use thunderforge_canvas_core::system_rules::DeclaredValueKind;
    match value {
        DeclaredValueKind::Number(n) => Some(*n),
        other => other.as_integer().map(f64::from),
    }
}

/// One actor's stored slots, and the world it is in.
async fn actor_world(conn: &mut sqlx::PgConnection, actor_id: Uuid) -> Result<Uuid, Error> {
    sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Actor not found"))
}

async fn actor_slots(conn: &mut sqlx::PgConnection, actor_id: Uuid) -> ActorSlots {
    sqlx::query!(
        "SELECT ability_data, resource_data, proficiency_data, trait_data
         FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor_id
    )
    .fetch_one(&mut *conn)
    .await
    .map(|row| ActorSlots {
        ability_data: row.ability_data,
        resource_data: row.resource_data,
        proficiency_data: row.proficiency_data,
        trait_data: row.trait_data,
    })
    .unwrap_or_default()
}

/// The system a world is being played with, if it has one.
async fn world_system(conn: &mut sqlx::PgConnection, world_id: Uuid) -> Result<String, Error> {
    sqlx::query_scalar!(
        "SELECT game_system_id FROM worlds WHERE id = $1 LIMIT 1",
        world_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("World not found"))?
    .ok_or_else(|| Error::new("This world has no game system, so it declares no checks"))
}

/// A manifest check, shown to its system's adjudicator.
///
/// The context is what this table plays by: the world's effective system
/// settings, keyed by setting id. That is all the host knows to hand over. A
/// roll that is judged against more — a target, a modifier off the sheet —
/// is a pack's own mutation, which gathers it and calls the same function.
pub async fn judge_check_pg(
    conn: &mut sqlx::PgConnection,
    adjudicate: AdjudicatorFn,
    world_id: Uuid,
    system_id: &str,
    declarations: Vec<SystemSetting>,
    check_id: &str,
    resolution: &RollResolution,
) -> Result<Option<RollOutcome>, String> {
    let settings =
        world_system_settings::read_effective_pg(conn, world_id, system_id, declarations)
            .await
            .map_err(|_| "Failed to read this world's system settings".to_string())?;
    let context = serde_json::Value::Object(
        settings
            .into_iter()
            .map(|setting| (setting.declaration.id, setting.value))
            .collect(),
    );
    let dice = kept_dice(resolution);
    let facts = RollFacts {
        check: check_id,
        dice: &dice,
        total: roll_value(resolution),
    };
    Ok(adjudicate(&facts, &context))
}

/// Testable core of `RollCheckMutation::roll_check`.
///
/// The order is the point, and it is the same order `roll_dice_impl` uses:
/// every refusal happens before anything is looked up, and the roll happens
/// last. An unknown check id, an actor in another world and a caller without
/// permission all return before a die exists — and, because the roll is
/// produced by `roll_dice_impl`, a refusal here leaves no `world_roll_records`
/// row for the same reason a malformed formula does.
pub async fn roll_check_impl<R: rand::Rng>(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    actor_id: Uuid,
    check_id: String,
    advantage: Advantage,
    rng: &mut R,
) -> GraphQLResult<GraphQLRollResolution> {
    roll_check_from_impl(
        state,
        user_id,
        is_admin,
        world_id,
        actor_id,
        check_id,
        advantage,
        RollSource::App,
        rng,
    )
    .await
}

/// [`roll_check_impl`], saying where the check was asked from (spec 123).
#[allow(clippy::too_many_arguments)]
pub async fn roll_check_from_impl<R: rand::Rng>(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    actor_id: Uuid,
    check_id: String,
    advantage: Advantage,
    source: RollSource,
    rng: &mut R,
) -> GraphQLResult<GraphQLRollResolution> {
    // The actor must be in the world the caller named. Without this an actor
    // id from another table could be rolled "into" a world the caller happens
    // to belong to, and the record would name the wrong table.
    let (actor_world_id, system_id, slots) = {
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let actor_world_id = actor_world(&mut conn, actor_id).await?;
        let system_id = world_system(&mut conn, world_id).await?;
        let slots = actor_slots(&mut conn, actor_id).await;
        (actor_world_id, system_id, slots)
    };

    if actor_world_id != world_id {
        return Err(Error::new("That character is not in this world"));
    }

    // A sheet is not a permission bypass: the same requirement as any other
    // action on this actor, through the same function.
    require_actor_permission(
        state,
        user_id,
        is_admin,
        actor_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    // Also gated inside `roll_dice_impl`; refused here before any check is resolved.
    refuse_world_if_paused(state, world_id).await?;
    // Spec 084: a system that does not roll with advantage says so before
    // anything else is looked up.
    if advantage != Advantage::Normal && facets_for(&system_id).is_none() {
        return Err(Error::new(NO_ADVANTAGE));
    }

    // The id is matched against what the system declared. It is never parsed,
    // never interpolated and never reaches the dice crate — a caller who
    // guesses wrong gets a refusal, not an evaluation.
    let checks = checks_for_system(&state.directories.systems_dir, &system_id);
    let check = checks
        .iter()
        .find(|check| check.id == check_id)
        .ok_or_else(|| Error::new("This system declares no such check"))?;

    let values = DeclaredValues::new(declared_values_for_actor(
        &state.directories.systems_dir,
        &system_id,
        &slots,
    ));
    let bindings = bindings_for_check(check, &values).map_err(Error::new)?;
    // Spec 126 (R3): the roller's conditions shape the check, and say so.
    let rules = {
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        crate::rules::checks::CheckRules::load_pg(
            &mut conn,
            &state.directories.systems_dir,
            &system_id,
            actor_id,
            &check.id,
            check.group.as_deref(),
            advantage,
        )
        .await
        .map_err(|_| Error::new("Failed to read the character's conditions"))?
    };
    // Spec 084: the system shapes the formula (advantage, Halfling Luck)
    // against the sheet, and the record says what the roll was for.
    let trait_data = slots.trait_data.clone().unwrap_or(serde_json::Value::Null);
    let shaped = shape_roll(
        &system_id,
        ShapeInput {
            kind: RollKind::Check,
            formula: &check.formula,
            trait_data: &trait_data,
            advantage: rules.advantage,
            melee: false,
            item_properties: &[],
        },
    )
    .map_err(Error::new)?;
    let mut facets = shaped.facets;
    facets.extend(rules.facets());
    let meta = RollMeta {
        actor_id: Some(actor_id),
        roll_kind: Some(RollKind::Check),
        check_id: Some(check.id.clone()),
        facets,
        source,
        ..RollMeta::default()
    };

    // And now the ordinary path, with a formula the client never saw. If the
    // system judges its rolls (spec 067 FR-032), its adjudicator is shown the
    // result and what this table plays by, and the verdict is stored with the
    // roll. A system without one is rolled and recorded as before.
    let adjudicate = contribution_for(&system_id).and_then(|pack| pack.adjudicate);
    let declarations =
        world_system_settings::declarations_for_system(&state.directories.systems_dir, &system_id);
    let check_id = check.id.clone();
    roll_and_settle_pg(
        state,
        user_id,
        RollDiceInput {
            world_id,
            formula: rules.formula(&shaped.formula),
            bindings: Some(bindings),
            // Spec 081: a check is rolled for the table, by its name.
            visibility: None,
            label: Some(check.label.clone()),
            speaker_token_id: None,
        },
        meta,
        rng,
        move |conn, resolution| {
            Box::pin(async move {
                let Some(adjudicate) = adjudicate else {
                    return Ok((None, ()));
                };
                let judged = judge_check_pg(
                    conn,
                    adjudicate,
                    world_id,
                    &system_id,
                    declarations,
                    &check_id,
                    resolution,
                )
                .await?;
                Ok((judged, ()))
            })
        },
    )
    .await
    .map(|(resolution, ())| resolution)
}

#[derive(Default)]
pub struct RollCheckQuery;

#[async_graphql::Object]
impl RollCheckQuery {
    /// The checks this world's system declares, for a sheet to offer.
    ///
    /// Empty for a system that declares none (FR-037), which is a real answer
    /// and not a failure: seven of the eight bundled packs are that case, and
    /// their sheets show no check button rather than an invented one.
    async fn system_checks(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLSystemCheck>> {
        let state = app_state(ctx)?;
        let Some(system_id) = member_world_system(ctx, world_id).await? else {
            return Ok(Vec::new());
        };

        Ok(
            checks_for_system(&state.directories.systems_dir, &system_id)
                .iter()
                .map(GraphQLSystemCheck::from)
                .collect(),
        )
    }

    /// Spec 084 research R6: the item properties this world's system
    /// declares, for the item editor. Empty for a pack that declares none.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn system_item_properties(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<crate::graphql::types::types_rolls::RollFacet>> {
        let state = app_state(ctx)?;
        let Some(system_id) = member_world_system(ctx, world_id).await? else {
            return Ok(Vec::new());
        };
        Ok(crate::combat::item_properties::item_properties_for_system(
            &state.directories.systems_dir,
            &system_id,
        )
        .into_iter()
        .map(|property| crate::graphql::types::types_rolls::RollFacet {
            id: property.id,
            label: property.label,
        })
        .collect())
    }

    /// Spec 084 FR-018: whether this world's system rolls a check or an
    /// attack with advantage, so a sheet offers the choice only where the
    /// server would take it.
    async fn rolls_with_advantage(&self, ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<bool> {
        let system_id = member_world_system(ctx, world_id).await?;
        Ok(rolls_with_advantage(system_id.as_deref()))
    }
}

/// True when the system registers a roll-facets slot (spec 084).
pub(crate) fn rolls_with_advantage(system_id: Option<&str>) -> bool {
    system_id.is_some_and(|id| facets_for(id).is_some())
}

/// The world's game system, for a member of that world.
async fn member_world_system(ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<Option<String>> {
    let state = app_state(ctx)?;
    let auth_user = authenticated_user(ctx)?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let user_id = auth_user.user_id;
    crate::auth::world_membership::require_world_member_pg(&mut conn, user_id, world_id)
        .await
        .map_err(|_| Error::new("You must be a member of this world"))?;
    sqlx::query_scalar!(
        "SELECT game_system_id FROM worlds WHERE id = $1 LIMIT 1",
        world_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("World not found"))
}

#[derive(Default)]
pub struct RollCheckMutation;

#[async_graphql::Object]
impl RollCheckMutation {
    /// Roll a check the world's system declares, against one actor's values.
    ///
    /// Resolved server-side and recorded exactly as `rollDice` is. There is
    /// deliberately no formula argument, no value argument and no outcome
    /// argument: the dice, the numbers and the result are the system's and the
    /// server's, never the sheet's (FR-035).
    async fn roll_check(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        actor_id: Uuid,
        check_id: String,
        #[graphql(default_with = "Some(GraphQLAdvantage::Normal)")] advantage: Option<
            GraphQLAdvantage,
        >,
    ) -> GraphQLResult<GraphQLRollResolution> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        // Same construction as `rollDice`, and for the same reason — see the
        // comment there. This module owns no randomness of its own.
        let mut rng = rand::rngs::StdRng::from_rng(&mut rand::rng());
        roll_check_from_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            world_id,
            actor_id,
            check_id,
            advantage.unwrap_or_default().into(),
            crate::graphql::mutations_roll::source_of(ctx),
            &mut rng,
        )
        .await
    }
}

#[cfg(test)]
#[path = "mutations_roll_check_tests.rs"]
pub(crate) mod tests;
