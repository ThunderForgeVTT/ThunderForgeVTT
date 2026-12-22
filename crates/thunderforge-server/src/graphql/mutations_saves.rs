//! Saving throws and active effects over GraphQL (spec 126 US2,
//! contracts/graphql.md).
//!
//! Thin: authorisation and the rules live in `combat::save` and
//! `combat::effects`; this shapes what one viewer may read. A save's target
//! is named through the scene's sight, as an attack's is, and a hidden save
//! never reaches a player (FR-014).

use async_graphql::{
    Context, Enum, Error, InputObject, Object, Result as GraphQLResult, SimpleObject,
};
use thunderforge_rules::block::{DamageOutcome, DcRule, Outcome, RulesBlock, SaveDecl};
use uuid::Uuid;

use crate::auth::world_membership::is_dm_of_world;
use crate::combat::effects::{self, EffectRecord};
use crate::combat::records::OfferRecord;
use crate::combat::save::{self, SaveRecord, SaveRequest};
use crate::graphql::types::RollVisibility;
use crate::graphql::types::types_attacks::{
    GraphQLAttackParty, GraphQLOffer, Sights, build_offers_pg,
};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;
use async_graphql::ErrorExtensions;

#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "SaveStatus")]
pub enum SaveStatus {
    Rolled,
    /// Its player rolls it (R7).
    AwaitingRoll,
    /// No modifier on the sheet: a Game Master gives one.
    NeedsModifier,
    /// A condition fails it without a roll.
    AutoFailed,
    /// Its effect ended first.
    NotRolled,
}

impl SaveStatus {
    fn from_db_str(value: &str) -> Self {
        match value {
            save::SAVE_AWAITING => SaveStatus::AwaitingRoll,
            save::SAVE_NEEDS_MODIFIER => SaveStatus::NeedsModifier,
            save::SAVE_AUTO_FAILED => SaveStatus::AutoFailed,
            save::SAVE_NOT_ROLLED => SaveStatus::NotRolled,
            _ => SaveStatus::Rolled,
        }
    }
}

#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "SaveOutcome")]
pub enum SaveOutcome {
    Success,
    Failure,
}

#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "SaveCause")]
pub enum SaveCause {
    Ability,
    Item,
    AdHoc,
    Repeat,
    Concentration,
}

impl SaveCause {
    fn from_db_str(value: &str) -> Self {
        match value {
            save::CAUSE_ITEM => SaveCause::Item,
            save::CAUSE_AD_HOC => SaveCause::AdHoc,
            save::CAUSE_REPEAT => SaveCause::Repeat,
            save::CAUSE_CONCENTRATION => SaveCause::Concentration,
            _ => SaveCause::Ability,
        }
    }
}

/// One target's save, as a viewer reads it.
#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "Save")]
pub struct GraphQLSave {
    pub id: Uuid,
    pub scene_id: Uuid,
    /// The saves of one call share it.
    pub action_id: Uuid,
    pub effect_id: Option<Uuid>,
    pub cause: SaveCause,
    /// What called for it: the spell or ability's name, "Saving throw" for
    /// a Game Master's own.
    pub source_name: String,
    pub target: GraphQLAttackParty,
    /// The system's save ability id (`wisdom`).
    pub ability: String,
    pub dc: i32,
    pub total: Option<i32>,
    pub status: SaveStatus,
    pub outcome: Option<SaveOutcome>,
    /// Why it was rolled and judged as it was (fixed codes).
    pub reasons: Vec<String>,
    /// What the sheet says that the rules could only remind of.
    pub reminders: Vec<String>,
    /// The part of the outcome left to the table.
    pub ruling: Option<String>,
    pub visibility: RollVisibility,
    /// Whether this viewer may roll it now.
    pub may_roll: bool,
    /// Whether this viewer may give its modifier.
    pub may_answer: bool,
    pub created_at: chrono::NaiveDateTime,
}

/// One `callForSave`.
#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "SaveAction")]
pub struct GraphQLSaveAction {
    pub id: Uuid,
    pub effect_id: Option<Uuid>,
    pub saves: Vec<GraphQLSave>,
    pub offers: Vec<GraphQLOffer>,
}

/// A save settled later.
#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "SaveResolution")]
pub struct GraphQLSaveResolution {
    pub save: GraphQLSave,
    pub offers: Vec<GraphQLOffer>,
}

#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "EffectEndedReason")]
pub enum EffectEndedReason {
    Duration,
    ConcentrationLost,
    ConcentrationReplaced,
    Incapacitated,
    ByPerson,
    Saved,
}

impl EffectEndedReason {
    fn from_db_str(value: &str) -> Option<Self> {
        Some(match value {
            effects::ENDED_DURATION => EffectEndedReason::Duration,
            effects::ENDED_CONCENTRATION_LOST => EffectEndedReason::ConcentrationLost,
            effects::ENDED_CONCENTRATION_REPLACED => EffectEndedReason::ConcentrationReplaced,
            effects::ENDED_INCAPACITATED => EffectEndedReason::Incapacitated,
            effects::ENDED_BY_PERSON => EffectEndedReason::ByPerson,
            effects::ENDED_SAVED => EffectEndedReason::Saved,
            _ => return None,
        })
    }
}

/// An effect a source keeps running on the board (R9).
#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "ActiveEffect")]
pub struct GraphQLActiveEffect {
    pub id: Uuid,
    pub scene_id: Uuid,
    pub name: String,
    pub caster: Option<GraphQLAttackParty>,
    pub concentration: bool,
    pub active: bool,
    pub ended_reason: Option<EffectEndedReason>,
    /// The round it ends in, inside a turn order.
    pub ends_round: Option<i32>,
    /// Outside a turn order: when it runs out (shown, ended by people).
    pub ends_wall_clock: Option<chrono::NaiveDateTime>,
    /// Whether this viewer may end it.
    pub may_end: bool,
    pub updated_at: chrono::NaiveDateTime,
}

#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "SaveDamage")]
pub enum SaveDamage {
    Full,
    Half,
    None,
}

#[derive(InputObject, Clone, Debug)]
pub struct SaveOutcomeInput {
    pub damage: SaveDamage,
    #[graphql(default)]
    pub conditions: Vec<String>,
    pub ruling: Option<String>,
}

/// A Game Master's save with no entry behind it (a trap).
#[derive(InputObject, Clone, Debug)]
pub struct AdHocSaveInput {
    pub ability: String,
    pub dc: i32,
    pub on_fail: SaveOutcomeInput,
    pub on_success: SaveOutcomeInput,
}

#[derive(InputObject, Clone, Debug)]
pub struct CallForSaveInput {
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub caster_token_id: Option<Uuid>,
    pub ability_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub ad_hoc: Option<AdHocSaveInput>,
    pub target_token_ids: Vec<Uuid>,
    pub visibility: Option<RollVisibility>,
}

fn outcome_of(input: SaveOutcomeInput) -> Outcome {
    Outcome {
        damage: match input.damage {
            SaveDamage::Full => DamageOutcome::Full,
            SaveDamage::Half => DamageOutcome::Half,
            SaveDamage::None => DamageOutcome::None,
        },
        conditions: input.conditions,
        ruling: input.ruling.filter(|r| !r.trim().is_empty()),
    }
}

impl From<CallForSaveInput> for SaveRequest {
    fn from(input: CallForSaveInput) -> Self {
        SaveRequest {
            world_id: input.world_id,
            scene_id: input.scene_id,
            caster_token_id: input.caster_token_id,
            ability_id: input.ability_id,
            item_id: input.item_id,
            ad_hoc: input.ad_hoc.map(|a| SaveDecl {
                ability: a.ability,
                dc: DcRule::Fixed { fixed: a.dc },
                on_fail: outcome_of(a.on_fail),
                on_success: outcome_of(a.on_success),
            }),
            target_token_ids: input.target_token_ids,
            visibility: input.visibility.map(|v| {
                crate::rolls::visibility::Visibility::from(v)
                    .as_str()
                    .to_string()
            }),
        }
    }
}

fn visibility_of(value: &str) -> RollVisibility {
    match value {
        "gm_only" => RollVisibility::GmOnly,
        "gm_eyes" => RollVisibility::GmEyes,
        _ => RollVisibility::Everyone,
    }
}

fn texts(cells: &[Option<String>]) -> Vec<String> {
    cells.iter().flatten().cloned().collect()
}

/// Saves as `sights`' viewer may read them, in the order given.
pub async fn build_saves_pg(
    conn: &mut sqlx::PgConnection,
    sights: &mut Sights<'_>,
    saves: Vec<SaveRecord>,
) -> Result<Vec<GraphQLSave>, sqlx::Error> {
    let (viewer, is_admin) = sights.viewer();
    let mut out = Vec::with_capacity(saves.len());
    for row in saves {
        let label = crate::combat::attack::token_label_pg(&mut *conn, row.target_token_id)
            .await
            .unwrap_or_else(|_| crate::combat::redaction::UNKNOWN.to_string());
        let target = sights
            .party_pg(&mut *conn, row.scene_id, Some(row.target_token_id), &label)
            .await?;
        let may_roll = save::may_roll_pg(&mut *conn, viewer, is_admin, &row).await?;
        let may_answer = row.status == save::SAVE_NEEDS_MODIFIER
            && crate::auth::world_membership::actor_in_world_pg(
                &mut *conn,
                viewer,
                is_admin,
                row.world_id,
            )
            .await
            .runs_the_world();
        out.push(GraphQLSave {
            id: row.id,
            scene_id: row.scene_id,
            action_id: row.action_id,
            effect_id: row.effect_id,
            cause: SaveCause::from_db_str(&row.cause),
            source_name: row
                .source_name
                .clone()
                .unwrap_or_else(|| "Saving throw".to_string()),
            target,
            ability: row.ability.clone(),
            dc: row.dc,
            total: row.total,
            status: SaveStatus::from_db_str(&row.status),
            outcome: match row.outcome.as_deref() {
                Some("success") => Some(SaveOutcome::Success),
                Some("failure") => Some(SaveOutcome::Failure),
                _ => None,
            },
            reasons: texts(&row.reasons),
            reminders: texts(&row.reminders),
            ruling: row.ruling.clone(),
            visibility: visibility_of(&row.visibility),
            may_roll,
            may_answer,
            created_at: row.created_at,
        });
    }
    Ok(out)
}

/// Effects as `sights`' viewer may read them.
pub async fn build_effects_pg(
    conn: &mut sqlx::PgConnection,
    sights: &mut Sights<'_>,
    effects: Vec<EffectRecord>,
) -> Result<Vec<GraphQLActiveEffect>, sqlx::Error> {
    let (viewer, is_admin) = sights.viewer();
    let mut out = Vec::with_capacity(effects.len());
    for row in effects {
        let caster = match row.caster_token_id {
            Some(token) => {
                let label = crate::combat::attack::token_label_pg(&mut *conn, token)
                    .await
                    .unwrap_or_else(|_| crate::combat::redaction::UNKNOWN.to_string());
                Some(
                    sights
                        .party_pg(&mut *conn, row.scene_id, Some(token), &label)
                        .await?,
                )
            }
            None => None,
        };
        let may_end = row.status == effects::EFFECT_ACTIVE
            && effects::may_end_pg(&mut *conn, viewer, is_admin, &row).await?;
        out.push(GraphQLActiveEffect {
            id: row.id,
            scene_id: row.scene_id,
            name: row.name.clone(),
            caster,
            concentration: row.concentration,
            active: row.status == effects::EFFECT_ACTIVE,
            ended_reason: row
                .ended_reason
                .as_deref()
                .and_then(EffectEndedReason::from_db_str),
            ends_round: row.ends_round,
            ends_wall_clock: row.ends_wall_clock,
            may_end,
            updated_at: row.updated_at,
        });
    }
    Ok(out)
}

async fn conn_of(state: &AppState) -> GraphQLResult<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))
}

pub async fn call_for_save_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: CallForSaveInput,
) -> GraphQLResult<GraphQLSaveAction> {
    let systems_dir = &state.directories.systems_dir;
    let mut conn = conn_of(state).await?;
    // The same RNG `rollDice` uses (ADR-044).
    let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::from_rng(&mut rand::rng());
    let request = SaveRequest::from(input);
    let done = save::call_for_save_pg(
        &mut conn,
        systems_dir,
        user_id,
        is_admin,
        &request,
        &mut rng,
    )
    .await?;
    let mut sights = Sights::new(systems_dir, user_id, is_admin);
    let saves = build_saves_pg(&mut conn, &mut sights, done.saves)
        .await
        .map_err(|e| Error::new(format!("Failed to read the saves: {e}")))?;
    let offers = build_offers_pg(&mut conn, &mut sights, done.offers)
        .await
        .map_err(|e| Error::new(format!("Failed to read the offers: {e}")))?;
    Ok(GraphQLSaveAction {
        id: done.action_id,
        effect_id: done.effect_id,
        saves,
        offers,
    })
}

async fn resolution(
    state: &AppState,
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    save: SaveRecord,
    offers: Vec<OfferRecord>,
) -> GraphQLResult<GraphQLSaveResolution> {
    let mut sights = Sights::new(&state.directories.systems_dir, user_id, is_admin);
    let save = build_saves_pg(conn, &mut sights, vec![save])
        .await
        .map_err(|e| Error::new(format!("Failed to read the save: {e}")))?
        .pop()
        .ok_or_else(|| Error::new("Failed to read the save"))?;
    let offers = build_offers_pg(conn, &mut sights, offers)
        .await
        .map_err(|e| Error::new(format!("Failed to read the offers: {e}")))?;
    Ok(GraphQLSaveResolution { save, offers })
}

pub async fn roll_save_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    save_id: Uuid,
) -> GraphQLResult<GraphQLSaveResolution> {
    let mut conn = conn_of(state).await?;
    let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::from_rng(&mut rand::rng());
    let done = save::roll_save_pg(
        &mut conn,
        &state.directories.systems_dir,
        user_id,
        is_admin,
        save_id,
        &mut rng,
    )
    .await?;
    resolution(state, &mut conn, user_id, is_admin, done.save, done.offers).await
}

pub async fn answer_save_modifier_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    save_id: Uuid,
    modifier: i32,
) -> GraphQLResult<GraphQLSaveResolution> {
    let mut conn = conn_of(state).await?;
    let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::from_rng(&mut rand::rng());
    let done = save::answer_save_modifier_pg(
        &mut conn,
        &state.directories.systems_dir,
        user_id,
        is_admin,
        save_id,
        modifier,
        &mut rng,
    )
    .await?;
    resolution(state, &mut conn, user_id, is_admin, done.save, done.offers).await
}

pub async fn end_active_effect_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    effect_id: Uuid,
) -> GraphQLResult<GraphQLActiveEffect> {
    let mut conn = conn_of(state).await?;
    let ended = effects::end_effect_by_person_pg(&mut conn, user_id, is_admin, effect_id).await?;
    let mut sights = Sights::new(&state.directories.systems_dir, user_id, is_admin);
    build_effects_pg(&mut conn, &mut sights, vec![ended])
        .await
        .map_err(|e| Error::new(format!("Failed to read the effect: {e}")))?
        .pop()
        .ok_or_else(|| Error::new("Failed to read the effect"))
}

pub async fn update_world_players_roll_saves_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    enabled: bool,
) -> GraphQLResult<crate::graphql::types::GraphQLWorld> {
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the Game Master may choose who rolls saves",
        ));
    }
    let mut conn = conn_of(state).await?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let updated = sqlx::query_as!(
        crate::models::World,
        "UPDATE worlds SET players_roll_saves = $2 WHERE id = $1
         RETURNING id, name, description, game_system_id, interface_pack_id, created_by,
                   updated_by, created_at, updated_at, session_notes,
                   allow_player_created_actors, genie_resource_carryover_enabled,
                   default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                   allow_player_actor_art, rolls_cleared_at, players_recap,
                   players_recap_updated_at, link_previews",
        world_id,
        enabled,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to update who rolls saves"))?;
    Ok(crate::graphql::types::GraphQLWorld::from(updated))
}

/// An ability or item's rules, as just written.
#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "RulesEntry")]
pub struct GraphQLRulesEntry {
    pub id: Uuid,
    /// The `RulesBlock`, or null when cleared.
    pub rules: Option<serde_json::Value>,
}

/// Who may change an entry's rules: whoever may edit it.
pub const RULES_INVALID: &str = "RULES_INVALID";
pub const UNKNOWN_DAMAGE_TYPE: &str = "UNKNOWN_DAMAGE_TYPE";

/// Read a `RulesBlock` from JSON and check it against the world's system,
/// or say where it is wrong (`RULES_INVALID`).
pub(crate) fn rules_block_of(
    systems_dir: &str,
    system_id: Option<&str>,
    value: serde_json::Value,
) -> GraphQLResult<Option<serde_json::Value>> {
    if value.is_null() {
        return Ok(None);
    }
    let invalid = |path: String| {
        Error::new(format!("Those rules are not valid at {path}")).extend_with(move |_, ext| {
            ext.set("code", RULES_INVALID);
            ext.set("path", path.clone());
        })
    };
    let block: RulesBlock =
        serde_json::from_value(value.clone()).map_err(|e| invalid(e.to_string()))?;
    if let Some(system_id) = system_id
        && let Some(manifest) =
            crate::world_system_settings::manifest_of_system(systems_dir, system_id)
    {
        let rules = thunderforge_rules::manifest::CombatRules::from_manifest(&manifest);
        if let Some(save) = &block.save {
            let declared = rules
                .saves
                .as_ref()
                .is_some_and(|s| s.checks.contains_key(&save.ability));
            if !declared {
                return Err(invalid("save.ability".to_string()));
            }
            let conditions: Vec<String> =
                crate::actor_conditions::declarations_for_system(systems_dir, system_id)
                    .into_iter()
                    .map(|c| c.id)
                    .collect();
            for (side, outcome) in [("onFail", &save.on_fail), ("onSuccess", &save.on_success)] {
                for (i, c) in outcome.conditions.iter().enumerate() {
                    if !conditions.contains(c) {
                        return Err(invalid(format!("save.{side}.conditions[{i}]")));
                    }
                }
            }
        }
    }
    Ok(Some(serde_json::to_value(&block).unwrap_or(value)))
}

#[derive(Clone, Copy)]
pub enum EntryKind {
    Ability,
    Item,
}

async fn may_edit_entry(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    kind: EntryKind,
    id: Uuid,
) -> GraphQLResult<(Uuid, Option<String>)> {
    let mut conn = conn_of(state).await?;
    let row = match kind {
        EntryKind::Ability => sqlx::query!(
            "SELECT a.world_id, w.game_system_id FROM world_abilities a
             JOIN worlds w ON w.id = a.world_id WHERE a.id = $1",
            id
        )
        .fetch_optional(&mut *conn)
        .await
        .map(|r| r.map(|r| (r.world_id, r.game_system_id))),
        EntryKind::Item => sqlx::query!(
            "SELECT i.world_id, w.game_system_id FROM world_items i
             JOIN worlds w ON w.id = i.world_id WHERE i.id = $1",
            id
        )
        .fetch_optional(&mut *conn)
        .await
        .map(|r| r.map(|r| (r.world_id, r.game_system_id))),
    }
    .map_err(|_| Error::new("Failed to read the entry"))?
    .ok_or_else(|| Error::new("That entry is not there"))?;
    drop(conn);
    use crate::graphql::types::ActorPermissionLevel;
    match kind {
        EntryKind::Ability => {
            crate::auth::ability_permissions::require_ability_permission(
                state,
                user_id,
                is_admin,
                id,
                ActorPermissionLevel::Editor,
            )
            .await?
        }
        EntryKind::Item => {
            crate::auth::item_permissions::require_item_permission(
                state,
                user_id,
                is_admin,
                id,
                ActorPermissionLevel::Editor,
            )
            .await?
        }
    };
    Ok(row)
}

pub async fn set_entry_rules_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    kind: EntryKind,
    id: Uuid,
    rules: serde_json::Value,
) -> GraphQLResult<GraphQLRulesEntry> {
    let (world_id, system_id) = may_edit_entry(state, user_id, is_admin, kind, id).await?;
    let block = rules_block_of(&state.directories.systems_dir, system_id.as_deref(), rules)?;
    let mut conn = conn_of(state).await?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let written = match kind {
        EntryKind::Ability => {
            sqlx::query!(
                "UPDATE world_abilities SET rules = $2 WHERE id = $1",
                id,
                block
            )
            .execute(&mut *conn)
            .await
        }
        EntryKind::Item => {
            sqlx::query!("UPDATE world_items SET rules = $2 WHERE id = $1", id, block)
                .execute(&mut *conn)
                .await
        }
    }
    .map_err(|e| Error::new(format!("Failed to save the rules: {e}")))?;
    if written.rows_affected() != 1 {
        return Err(Error::new("That entry is not there"));
    }
    Ok(GraphQLRulesEntry { id, rules: block })
}

pub async fn set_effect_damage_type_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    kind: EntryKind,
    effect_id: Uuid,
    damage_type: Option<String>,
) -> GraphQLResult<bool> {
    let mut conn = conn_of(state).await?;
    let owner = match kind {
        EntryKind::Ability => {
            sqlx::query_scalar!(
                "SELECT ability_id FROM world_ability_effects WHERE id = $1",
                effect_id
            )
            .fetch_optional(&mut *conn)
            .await
        }
        EntryKind::Item => {
            sqlx::query_scalar!(
                "SELECT item_id FROM world_item_effects WHERE id = $1",
                effect_id
            )
            .fetch_optional(&mut *conn)
            .await
        }
    }
    .map_err(|_| Error::new("Failed to read the effect"))?
    .ok_or_else(|| Error::new("That effect is not there"))?;
    drop(conn);
    let (world_id, system_id) = may_edit_entry(state, user_id, is_admin, kind, owner).await?;
    let damage_type = damage_type.filter(|t| !t.trim().is_empty());
    if let (Some(t), Some(system_id)) = (&damage_type, &system_id) {
        let declared = crate::world_system_settings::manifest_of_system(
            &state.directories.systems_dir,
            system_id,
        )
        .and_then(|m| m.get("damageTypes").cloned())
        .and_then(|v| v.as_array().cloned())
        .map(|types| {
            types.iter().any(|d| {
                d.as_str() == Some(t.as_str())
                    || d.get("id").and_then(|i| i.as_str()) == Some(t.as_str())
            })
        });
        if declared == Some(false) {
            return Err(
                Error::new(format!("{t} is not a damage type this system declares"))
                    .extend_with(|_, ext| ext.set("code", UNKNOWN_DAMAGE_TYPE)),
            );
        }
    }
    let mut conn = conn_of(state).await?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let written = match kind {
        EntryKind::Ability => {
            sqlx::query!(
                "UPDATE world_ability_effects SET damage_type = $2 WHERE id = $1",
                effect_id,
                damage_type
            )
            .execute(&mut *conn)
            .await
        }
        EntryKind::Item => {
            sqlx::query!(
                "UPDATE world_item_effects SET damage_type = $2 WHERE id = $1",
                effect_id,
                damage_type
            )
            .execute(&mut *conn)
            .await
        }
    }
    .map_err(|e| Error::new(format!("Failed to save the damage type: {e}")))?;
    Ok(written.rows_affected() == 1)
}

#[derive(Default)]
pub struct SaveMutation;

#[Object]
impl SaveMutation {
    /// Spec 126 US2: call for a saving throw from up to twenty creatures, as
    /// one action. Rolled and judged on the server (unless the world lets
    /// players roll their own); each outcome is offered to whoever controls
    /// the creature.
    async fn call_for_save(
        &self,
        ctx: &Context<'_>,
        input: CallForSaveInput,
    ) -> GraphQLResult<GraphQLSaveAction> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        call_for_save_impl(state, user.user_id, user.is_admin, input).await
    }

    /// Roll a save that waits for its player (R7). Its controller, or a Game
    /// Master.
    async fn roll_save(
        &self,
        ctx: &Context<'_>,
        save_id: Uuid,
    ) -> GraphQLResult<GraphQLSaveResolution> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        roll_save_impl(state, user.user_id, user.is_admin, save_id).await
    }

    /// Give the modifier for a creature whose sheet has none. Game Master
    /// only.
    async fn answer_save_modifier(
        &self,
        ctx: &Context<'_>,
        save_id: Uuid,
        modifier: i32,
    ) -> GraphQLResult<GraphQLSaveResolution> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        answer_save_modifier_impl(state, user.user_id, user.is_admin, save_id, modifier).await
    }

    /// End an active effect: its conditions go, its waiting saves are not
    /// rolled. The caster's controller, or a Game Master.
    async fn end_active_effect(
        &self,
        ctx: &Context<'_>,
        effect_id: Uuid,
    ) -> GraphQLResult<GraphQLActiveEffect> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        end_active_effect_impl(state, user.user_id, user.is_admin, effect_id).await
    }

    /// Whether players roll their own characters' saves (R7). Off unless
    /// switched on. Game Master only.
    async fn update_world_players_roll_saves(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        enabled: bool,
    ) -> GraphQLResult<crate::graphql::types::GraphQLWorld> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        update_world_players_roll_saves_impl(state, user.user_id, user.is_admin, world_id, enabled)
            .await
    }

    /// An ability's rules (R8): its save, outcomes, repeat, duration and
    /// concentration. A JSON null clears them.
    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("ability".to_owned())))]
    async fn set_ability_rules(
        &self,
        ctx: &Context<'_>,
        ability_id: Uuid,
        rules: serde_json::Value,
    ) -> GraphQLResult<GraphQLRulesEntry> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        set_entry_rules_impl(
            state,
            user.user_id,
            user.is_admin,
            EntryKind::Ability,
            ability_id,
            rules,
        )
        .await
    }

    /// An item's rules, as `setAbilityRules`.
    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("item".to_owned())))]
    async fn set_item_rules(
        &self,
        ctx: &Context<'_>,
        item_id: Uuid,
        rules: serde_json::Value,
    ) -> GraphQLResult<GraphQLRulesEntry> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        set_entry_rules_impl(
            state,
            user.user_id,
            user.is_admin,
            EntryKind::Item,
            item_id,
            rules,
        )
        .await
    }

    /// The damage type of an ability's damage effect; null clears it. The
    /// type must be one the system declares.
    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("ability".to_owned())))]
    async fn set_ability_effect_damage_type(
        &self,
        ctx: &Context<'_>,
        effect_id: Uuid,
        damage_type: Option<String>,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        set_effect_damage_type_impl(
            state,
            user.user_id,
            user.is_admin,
            EntryKind::Ability,
            effect_id,
            damage_type,
        )
        .await
    }

    /// The damage type of an item's damage effect, as above.
    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("item".to_owned())))]
    async fn set_item_effect_damage_type(
        &self,
        ctx: &Context<'_>,
        effect_id: Uuid,
        damage_type: Option<String>,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        set_effect_damage_type_impl(
            state,
            user.user_id,
            user.is_admin,
            EntryKind::Item,
            effect_id,
            damage_type,
        )
        .await
    }
}

#[derive(Default)]
pub struct SaveQuery;

#[Object]
impl SaveQuery {
    /// A scene's saves, newest first, fifty at a time, as this viewer may
    /// see them. `before` is the last save of the previous page.
    async fn scene_saves(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
        before: Option<Uuid>,
    ) -> GraphQLResult<Vec<GraphQLSave>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = conn_of(state).await?;
        let world_id =
            sqlx::query_scalar!("SELECT world_id FROM scenes WHERE scene_id = $1", scene_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(|_| Error::new("Scene not found"))?;
        if !crate::auth::world_membership::actor_in_world_pg(
            &mut conn,
            user.user_id,
            user.is_admin,
            world_id,
        )
        .await
        .role
        .is_some()
            || user.is_admin
        {
            return Err(Error::new("You are not a member of this world"));
        }
        let before = match before {
            Some(id) => sqlx::query_scalar!("SELECT created_at FROM world_saves WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(|_| Error::new("Failed to load saves"))?,
            None => None,
        };
        let rows = save::scene_saves_pg(&mut conn, user.user_id, user.is_admin, scene_id, before)
            .await
            .map_err(|_| Error::new("Failed to load saves"))?;
        let mut sights = Sights::new(&state.directories.systems_dir, user.user_id, user.is_admin);
        build_saves_pg(&mut conn, &mut sights, rows)
            .await
            .map_err(|_| Error::new("Failed to load saves"))
    }

    /// A scene's active effects, and those that ended in the last hour.
    async fn scene_effects(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLActiveEffect>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = conn_of(state).await?;
        let world_id =
            sqlx::query_scalar!("SELECT world_id FROM scenes WHERE scene_id = $1", scene_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(|_| Error::new("Scene not found"))?;
        if !crate::auth::world_membership::actor_in_world_pg(
            &mut conn,
            user.user_id,
            user.is_admin,
            world_id,
        )
        .await
        .role
        .is_some()
            || user.is_admin
        {
            return Err(Error::new("You are not a member of this world"));
        }
        let rows = effects::scene_effects_pg(&mut conn, scene_id)
            .await
            .map_err(|_| Error::new("Failed to load effects"))?;
        let mut sights = Sights::new(&state.directories.systems_dir, user.user_id, user.is_admin);
        build_effects_pg(&mut conn, &mut sights, rows)
            .await
            .map_err(|_| Error::new("Failed to load effects"))
    }
}
