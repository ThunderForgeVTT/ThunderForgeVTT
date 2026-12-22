//! Saving throws on the server (spec 126 US2, R6, R7, R8).
//!
//! A caster's one action (`callForSave`) names a source — an ability or item
//! that declares a save, or a Game Master's ad-hoc save for a trap — and up
//! to twenty targets. In one transaction, for each target: the modifier is
//! found (the system's declared save check, else the ability modifier, else
//! a Game Master is asked), the target's conditions and standing modifiers
//! shape the roll, the server rolls it (or waits for its player, R7), it is
//! judged against the DC, a `world_saves` row is written, and its outcome is
//! offered as a hit's damage is (`world_offers`, new kinds), to whoever
//! controls the target. Damage is rolled once for the action.
//!
//! The rules are `thunderforge_rules::saves`; this reads and writes.

use std::collections::HashMap;

use rand::Rng;
use serde_json::Value;
use sqlx::Connection as _;
use thunderforge_canvas_core::roll_facets::{Advantage, RollKind, ShapeInput};
use thunderforge_combat::attack::roll;
use thunderforge_dice::{PlaceholderBindings, ResolutionKind};
use thunderforge_rules::block::{DamageOutcome, RulesBlock, SaveDecl};
use thunderforge_rules::conditions::EffectiveConditions;
use thunderforge_rules::manifest::{CombatRules, CombatSaves, read_field_path};
use thunderforge_rules::saves::{self as rules_saves, ModifierSource, SaveResult};
use uuid::Uuid;

use crate::combat::attack::FightRefusal;
use crate::combat::controllers::{may_act_for_pg, player_controllers_pg, token_control_pg};
use crate::combat::records::*;
use crate::models::NewRollRecord;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::rolls::facets::{RollMeta, RollSource, shape_roll};
use crate::rolls::visibility::Visibility;
use crate::world_events::{
    EVENT_CODE_OFFER_CHANGED, EVENT_CODE_ROLL_MADE, EVENT_CODE_SAVE_MADE, record_world_event_pg,
    roll_event_payload,
};

/// The most targets one call may name (contract: 1..=20).
pub const MAX_TARGETS: usize = 20;
/// Fixed refusal sentences (contracts/graphql.md error codes).
pub const SAVE_NOT_DECLARED: &str = "That has no saving throw declared (SAVE_NOT_DECLARED)";
pub const TARGET_LIMIT: &str = "A save may name between 1 and 20 targets (TARGET_LIMIT)";
pub const SAVE_NOT_AWAITING: &str = "That save is not waiting for a roll (SAVE_NOT_AWAITING)";
pub const SAVE_NOT_ASKING: &str = "That save is not waiting for a modifier (SAVE_NOT_AWAITING)";
pub const NO_SAVES: &str = "This world's game system declares no saving throws";
pub const NO_CASTER_DC: &str = "The caster has no save DC recorded";

pub const CAUSE_ABILITY: &str = "ability";
pub const CAUSE_ITEM: &str = "item";
pub const CAUSE_AD_HOC: &str = "ad_hoc";
pub const CAUSE_REPEAT: &str = "repeat";
pub const CAUSE_CONCENTRATION: &str = "concentration";

pub const SAVE_ROLLED: &str = "rolled";
pub const SAVE_AWAITING: &str = "awaiting_roll";
pub const SAVE_NEEDS_MODIFIER: &str = "needs_modifier";
pub const SAVE_AUTO_FAILED: &str = "auto_failed";
pub const SAVE_NOT_ROLLED: &str = "not_rolled";

/// One `callForSave`.
#[derive(Debug, Clone, Default)]
pub struct SaveRequest {
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub caster_token_id: Option<Uuid>,
    pub ability_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    /// A Game Master's save with no entry behind it (a trap).
    pub ad_hoc: Option<SaveDecl>,
    pub target_token_ids: Vec<Uuid>,
    /// `everyone`, `gm_eyes` or `gm_only`; the cause's when absent.
    pub visibility: Option<String>,
}

/// One target's save, as stored.
#[derive(Debug, Clone)]
pub struct SaveRecord {
    pub id: Uuid,
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub action_id: Uuid,
    pub effect_id: Option<Uuid>,
    pub cause: String,
    pub target_token_id: Uuid,
    pub ability: String,
    pub dc: i32,
    pub roll_id: Option<Uuid>,
    pub total: Option<i32>,
    pub status: String,
    pub outcome: Option<String>,
    pub reasons: Vec<Option<String>>,
    pub visibility: String,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    pub source_name: Option<String>,
    pub ruling: Option<String>,
    pub reminders: Vec<Option<String>>,
    pub decl: Option<Value>,
    pub damage_rolled: Option<i32>,
}

/// What one call did.
#[derive(Debug, Clone)]
pub struct SaveAction {
    pub action_id: Uuid,
    pub saves: Vec<SaveRecord>,
    pub offers: Vec<OfferRecord>,
    /// The effect the source keeps running, when it has a duration,
    /// concentration or a repeat.
    pub effect_id: Option<Uuid>,
}

/// One save resolved later (`rollSave`, `answerSaveModifier`).
#[derive(Debug, Clone)]
pub struct SaveResolved {
    pub save: SaveRecord,
    pub offers: Vec<OfferRecord>,
}

/// Everything a target's save is resolved with.
pub(crate) struct SaveContext<'a> {
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub system_id: &'a str,
    pub saves: &'a CombatSaves,
    pub rules: &'a CombatRules,
    pub decl: &'a SaveDecl,
    pub dc: i32,
    pub cause: &'a str,
    pub source_name: &'a str,
    pub effect_id: Option<Uuid>,
    pub action_id: Uuid,
    pub visibility: &'a str,
    pub damage: Option<i32>,
    pub user_id: Uuid,
    pub auto_apply: bool,
    pub players_roll: bool,
}

/// How a target's save is to be settled.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Settle {
    /// Roll it now unless its player rolls their own (R7).
    Now,
    /// Its player asked for the roll.
    Roll,
    /// A Game Master gave the modifier.
    Modifier(i32),
}

pub async fn save_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<SaveRecord>, sqlx::Error> {
    sqlx::query_as!(
        SaveRecord,
        "SELECT id, world_id, scene_id, action_id, effect_id, cause, target_token_id, ability, dc,
                roll_id, total, status, outcome, reasons AS \"reasons: Vec<Option<String>>\",
                visibility, created_by, updated_by, created_at, updated_at, source_name, ruling,
                reminders AS \"reminders: Vec<Option<String>>\", decl, damage_rolled
         FROM world_saves WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// The system a world plays, its manifest's combat rules, and its switches.
pub(crate) struct WorldRules {
    pub system_id: String,
    pub rules: CombatRules,
    pub auto_apply: bool,
    pub players_roll: bool,
}

pub(crate) async fn world_rules_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_id: Uuid,
) -> Result<WorldRules, FightRefusal> {
    let row = sqlx::query!(
        "SELECT game_system_id, auto_apply_npc_damage, players_roll_saves FROM worlds WHERE id = $1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| FightRefusal::NotFound("That world is not there".to_string()))?;
    let system_id = row
        .game_system_id
        .ok_or_else(|| FightRefusal::Invalid(NO_SAVES.to_string()))?;
    let rules = crate::world_system_settings::manifest_of_system(systems_dir, &system_id)
        .map(|manifest| CombatRules::from_manifest(&manifest))
        .unwrap_or_default();
    Ok(WorldRules {
        system_id,
        rules,
        auto_apply: row.auto_apply_npc_damage,
        players_roll: row.players_roll_saves,
    })
}

/// The entry a save comes from: its name, rules and damage.
struct Entry {
    name: String,
    rules: RulesBlock,
    damage: Vec<String>,
}

async fn entry_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    ability_id: Option<Uuid>,
    item_id: Option<Uuid>,
) -> Result<Entry, FightRefusal> {
    let not_there = || FightRefusal::NotFound("That ability or item is not there".to_string());
    let (name, rules, damage) = if let Some(id) = ability_id {
        let row = sqlx::query!(
            "SELECT name, rules FROM world_abilities WHERE id = $1 AND world_id = $2",
            id,
            world_id
        )
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(not_there)?;
        let damage = sqlx::query_scalar!(
            "SELECT formula FROM world_ability_effects
             WHERE ability_id = $1 AND effect_type = 'damage' ORDER BY sort_order",
            id
        )
        .fetch_all(&mut *conn)
        .await?;
        (row.name, row.rules, damage)
    } else if let Some(id) = item_id {
        let row = sqlx::query!(
            "SELECT name, rules FROM world_items WHERE id = $1 AND world_id = $2",
            id,
            world_id
        )
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(not_there)?;
        let damage = sqlx::query_scalar!(
            "SELECT formula FROM world_item_effects
             WHERE item_id = $1 AND effect_type = 'damage' ORDER BY sort_order",
            id
        )
        .fetch_all(&mut *conn)
        .await?;
        (row.name, row.rules, damage)
    } else {
        return Err(FightRefusal::Invalid(SAVE_NOT_DECLARED.to_string()));
    };
    let rules: RulesBlock = rules
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    if rules.save.is_none() {
        return Err(FightRefusal::Invalid(SAVE_NOT_DECLARED.to_string()));
    }
    Ok(Entry {
        name,
        rules,
        damage,
    })
}

/// Roll a formula and keep it as a roll record at `visibility`, in the
/// caller's transaction, telling the table as `roll_and_record_pg` does.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn roll_visible_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    user_id: Uuid,
    source: &str,
    label: &str,
    bindings: &PlaceholderBindings,
    meta: RollMeta,
    visibility: Visibility,
    rng: &mut R,
) -> Result<(Uuid, f64), FightRefusal> {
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
        visibility: visibility.as_str().to_string(),
        label: Some(
            label
                .chars()
                .take(crate::graphql::mutations_roll::MAX_ROLL_LABEL)
                .collect(),
        ),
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
    let id = crate::combat::attack::insert_roll_record_pg(&mut *conn, &record).await?;
    record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_ROLL_MADE,
        Some(roll_event_payload(id, visibility)),
        user_id,
    )
    .await
    .map_err(|_| FightRefusal::Failed("Failed to record the roll".to_string()))?;
    Ok((id, value))
}

fn visibility_of(value: &str) -> Visibility {
    match value {
        "gm_only" => Visibility::GmOnly,
        "gm_eyes" => Visibility::GmEyes,
        _ => Visibility::Everyone,
    }
}

/// Call for a save (one action).
pub async fn call_for_save_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    request: &SaveRequest,
    rng: &mut R,
) -> Result<SaveAction, FightRefusal> {
    if request.target_token_ids.is_empty() || request.target_token_ids.len() > MAX_TARGETS {
        return Err(FightRefusal::Invalid(TARGET_LIMIT.to_string()));
    }
    let world_id = request.world_id;
    refuse_if_paused_pg(&mut *conn, world_id)
        .await
        .map_err(FightRefusal::Paused)?;
    let runs_the_world =
        crate::auth::world_membership::actor_in_world_pg(&mut *conn, user_id, is_admin, world_id)
            .await
            .runs_the_world();
    let world = world_rules_pg(&mut *conn, systems_dir, world_id).await?;
    let saves = world
        .rules
        .saves
        .clone()
        .ok_or_else(|| FightRefusal::Invalid(NO_SAVES.to_string()))?;

    // The caster, and whether this person may act for it.
    let caster = match request.caster_token_id {
        Some(token) => {
            let control = token_control_pg(&mut *conn, token).await?.ok_or_else(|| {
                FightRefusal::NotFound("That creature is not on the board".to_string())
            })?;
            if control.world_id != world_id {
                return Err(FightRefusal::NotFound(
                    "That creature is not on the board".to_string(),
                ));
            }
            if !may_act_for_pg(&mut *conn, user_id, is_admin, &control).await? {
                return Err(FightRefusal::NotControlled);
            }
            Some(control)
        }
        None => None,
    };

    let (decl, rules, cause, name, damage_formulas) = match &request.ad_hoc {
        Some(decl) => {
            if !runs_the_world {
                return Err(FightRefusal::NotControlled);
            }
            (
                decl.clone(),
                RulesBlock::default(),
                CAUSE_AD_HOC,
                "Saving throw".to_string(),
                Vec::new(),
            )
        }
        None => {
            if caster.is_none() && !runs_the_world {
                return Err(FightRefusal::NotControlled);
            }
            let entry = entry_pg(&mut *conn, world_id, request.ability_id, request.item_id).await?;
            let decl = entry.rules.save.clone().expect("checked by entry_pg");
            let cause = if request.ability_id.is_some() {
                CAUSE_ABILITY
            } else {
                CAUSE_ITEM
            };
            (decl, entry.rules, cause, entry.name, entry.damage)
        }
    };
    if !saves.checks.contains_key(&decl.ability) && decl.ability.is_empty() {
        return Err(FightRefusal::Invalid(SAVE_NOT_DECLARED.to_string()));
    }

    let caster_sheet = match caster.as_ref().and_then(|c| c.actor_id) {
        Some(actor) => Some(sheet_value_pg(&mut *conn, actor).await?.0),
        None => None,
    };
    let dc = rules_saves::dc(&decl.dc, &saves, caster_sheet.as_ref())
        .ok_or_else(|| FightRefusal::Invalid(NO_CASTER_DC.to_string()))?;
    let visibility = request
        .visibility
        .clone()
        .filter(|v| matches!(v.as_str(), "everyone" | "gm_eyes" | "gm_only"))
        .unwrap_or_else(|| "everyone".to_string());
    if visibility != "everyone" && !runs_the_world {
        return Err(FightRefusal::Invalid(
            "Only a Game Master may hide a save".to_string(),
        ));
    }

    // Every target on this scene before anything is written.
    let on_scene: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT token_id FROM tokens WHERE scene_id = $1 AND token_id = ANY($2)",
        request.scene_id,
        &request.target_token_ids
    )
    .fetch_all(&mut *conn)
    .await?;
    if request
        .target_token_ids
        .iter()
        .any(|t| !on_scene.contains(t))
    {
        return Err(FightRefusal::NotFound(
            "A target is not on this scene".to_string(),
        ));
    }

    let mut tx = conn.begin().await?;
    let action_id = Uuid::now_v7();

    // The effect the source keeps running (R9).
    let effect_id = if rules.concentration || rules.duration.is_some() || rules.repeat.is_some() {
        Some(
            crate::combat::effects::start_effect_pg(
                &mut tx,
                &crate::combat::effects::NewEffect {
                    world_id,
                    scene_id: request.scene_id,
                    caster_token_id: caster.as_ref().map(|c| c.token_id),
                    caster_actor_id: caster.as_ref().and_then(|c| c.actor_id),
                    ability_id: request.ability_id,
                    item_id: request.item_id,
                    name: name.clone(),
                    concentration: rules.concentration,
                    duration: rules.duration,
                    repeat: rules.repeat.map(
                        |r| serde_json::json!({ "ability": decl.ability, "dc": dc, "at": r.at }),
                    ),
                    user_id,
                },
            )
            .await?,
        )
    } else {
        None
    };

    // Damage is rolled once for the action (5e "each creature takes …").
    let wants_damage =
        decl.on_fail.damage != DamageOutcome::None || decl.on_success.damage != DamageOutcome::None;
    let damage = if wants_damage && !damage_formulas.is_empty() {
        let formula = damage_formulas.join(" + ");
        let (_, value) = roll_visible_pg(
            &mut tx,
            world_id,
            user_id,
            &formula,
            &format!("{name} damage"),
            &PlaceholderBindings::new(),
            RollMeta {
                roll_kind: Some(RollKind::Damage),
                ..RollMeta::default()
            },
            visibility_of(&visibility),
            rng,
        )
        .await?;
        Some(value.max(0.0).floor() as i32)
    } else {
        None
    };

    let ctx = SaveContext {
        world_id,
        scene_id: request.scene_id,
        system_id: &world.system_id,
        saves: &saves,
        rules: &world.rules,
        decl: &decl,
        dc,
        cause,
        source_name: &name,
        effect_id,
        action_id,
        visibility: &visibility,
        damage,
        user_id,
        auto_apply: world.auto_apply,
        players_roll: world.players_roll,
    };
    let mut out = SaveAction {
        action_id,
        saves: Vec::new(),
        offers: Vec::new(),
        effect_id,
    };
    let actors = target_actors_pg(&mut tx, &request.target_token_ids).await?;
    let actor_ids: Vec<Uuid> = actors.values().flatten().copied().collect();
    let mut held =
        crate::actor_conditions::effective_by_actors_pg(&mut tx, systems_dir, &actor_ids).await?;
    for target in &request.target_token_ids {
        let in_force = actors
            .get(target)
            .copied()
            .flatten()
            .and_then(|a| held.remove(&a).map(|h| (a, h)));
        let (in_force, back) = match in_force {
            Some((actor, h)) => (h, Some(actor)),
            None => (EffectiveConditions::default(), None),
        };
        let (save, offers) = settle_target_pg(
            &mut tx,
            systems_dir,
            &ctx,
            *target,
            None,
            &in_force,
            Settle::Now,
            rng,
        )
        .await?;
        if let Some(actor) = back {
            held.insert(actor, in_force);
        }
        out.saves.push(save);
        out.offers.extend(offers);
    }
    tx.commit().await?;
    for save in &out.saves {
        crate::rules::metrics::save(save.outcome.as_deref().unwrap_or(&save.status));
    }
    Ok(out)
}

async fn target_actors_pg(
    conn: &mut sqlx::PgConnection,
    tokens: &[Uuid],
) -> Result<HashMap<Uuid, Option<Uuid>>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT token_id, actor_id FROM tokens WHERE token_id = ANY($1)",
        tokens
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|r| (r.token_id, r.actor_id))
    .collect())
}

/// The ability modifier from a score in `ability_data` (the d20 convention
/// every bundled d20 system shares: (score − 10) / 2, rounded down).
fn ability_modifier(sheet: &Value, ability: &str) -> Option<i32> {
    sheet
        .get("ability_data")
        .and_then(|a| a.get(ability))
        .and_then(Value::as_i64)
        .map(|score| ((score - 10) as f64 / 2.0).floor() as i32)
}

/// Resolve one target's save: decide its modifier, shape and roll it (or
/// wait), judge it, write it, and offer its outcome. `existing` is a stored
/// save being settled later.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn settle_target_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    ctx: &SaveContext<'_>,
    target: Uuid,
    existing: Option<Uuid>,
    in_force: &EffectiveConditions,
    settle: Settle,
    rng: &mut R,
) -> Result<(SaveRecord, Vec<OfferRecord>), FightRefusal> {
    let control = token_control_pg(&mut *conn, target)
        .await?
        .ok_or_else(|| FightRefusal::NotFound("That target is not on this scene".to_string()))?;
    let players = player_controllers_pg(&mut *conn, &control).await?;
    let (sheet, slots) = match control.actor_id {
        Some(actor) => sheet_value_pg(&mut *conn, actor).await?,
        None => (Value::Object(Default::default()), Default::default()),
    };
    let ability = ctx.decl.ability.as_str();

    // R6.1: the declared check, the ability modifier, or a Game Master.
    let checks =
        crate::graphql::mutations_roll_check::checks_for_system(systems_dir, ctx.system_id);
    let check = ctx
        .saves
        .checks
        .get(ability)
        .and_then(|id| checks.iter().find(|c| &c.id == id));
    let values = thunderforge_canvas_core::system_rules::DeclaredValues::new(
        crate::declared_values::declared_values_for_actor(systems_dir, ctx.system_id, &slots),
    );
    let bound = check.and_then(|c| {
        crate::graphql::mutations_roll_check::bindings_for_check(c, &values)
            .ok()
            .map(|b| (c, b))
    });
    let check_value = bound
        .as_ref()
        .map(|(_, b)| b.iter().map(|p| p.value).sum::<f64>().round() as i32);
    let source = match settle {
        Settle::Modifier(m) => ModifierSource::Ability(m),
        _ => rules_saves::modifier_source(
            ctx.saves,
            ability,
            check_value,
            ability_modifier(&sheet, ability),
        ),
    };

    // R3 and US2-6: conditions and standing modifiers.
    let mut modification = rules_saves::condition_effects(ctx.saves, ability, in_force);
    let standing = rules_saves::standing_modifiers(
        ctx.saves
            .modifiers_from
            .as_deref()
            .and_then(|path| read_field_path(&sheet, path)),
        ability,
    );
    modification.advantage |= standing.advantage;
    modification.disadvantage |= standing.disadvantage;
    let mut reasons: Vec<String> = modification.reasons.iter().map(|r| r.facet()).collect();
    reasons.extend(standing.reasons.iter().cloned());
    let immune = rules_saves::condition_immunities(
        ctx.rules
            .damage_traits
            .as_ref()
            .and_then(|t| read_field_path(&sheet, &t.condition_immunities)),
        in_force,
    );

    let awaits = matches!(settle, Settle::Now)
        && ctx.players_roll
        && !players.is_empty()
        && !modification.auto_fail;
    let (status, roll_id, total, result) = if modification.auto_fail {
        (SAVE_AUTO_FAILED, None, None, Some(SaveResult::Failure))
    } else if awaits {
        (SAVE_AWAITING, None, None, None)
    } else if matches!(source, ModifierSource::NeedsModifier) {
        (SAVE_NEEDS_MODIFIER, None, None, None)
    } else {
        let (formula, bindings): (String, PlaceholderBindings) = match (&source, &bound) {
            (ModifierSource::Check { .. }, Some((check, b))) => (
                check.formula.clone(),
                b.iter().map(|p| (p.name.clone(), p.value)).collect(),
            ),
            (ModifierSource::Ability(m), _) | (ModifierSource::Check { value: m, .. }, None) => {
                (format!("1d20 + {m}"), PlaceholderBindings::new())
            }
            (ModifierSource::NeedsModifier, _) => unreachable!("handled above"),
        };
        let rule = ctx.rules.advantage;
        let advantage = crate::rules::attack::combined_advantage(
            crate::rolls::facets::facets_for(ctx.system_id).is_some(),
            rule,
            Advantage::Normal,
            &modification,
        );
        let trait_data = sheet.get("trait_data").cloned().unwrap_or(Value::Null);
        let shaped = shape_roll(
            ctx.system_id,
            ShapeInput {
                kind: RollKind::Check,
                formula: &formula,
                trait_data: &trait_data,
                advantage,
                melee: false,
                item_properties: &[],
            },
        )
        .map_err(FightRefusal::Invalid)?;
        let mut formula = crate::rules::attack::with_penalty(&shaped.formula, modification.penalty);
        if standing.bonus != 0 {
            formula = format!("{formula} + {}", standing.bonus);
        }
        let mut facets = shaped.facets;
        facets.extend(reasons.iter().cloned());
        let label = format!("{}: {} save", ctx.source_name, capitalised(ability));
        let (roll_id, value) = roll_visible_pg(
            &mut *conn,
            ctx.world_id,
            ctx.user_id,
            &formula,
            &label,
            &bindings,
            RollMeta {
                actor_id: control.actor_id,
                roll_kind: Some(RollKind::Check),
                check_id: ctx.saves.checks.get(ability).cloned(),
                facets,
                source: RollSource::App,
                ..RollMeta::default()
            },
            visibility_of(ctx.visibility),
            rng,
        )
        .await?;
        let total = value.floor() as i32;
        (
            SAVE_ROLLED,
            Some(roll_id),
            Some(total),
            Some(rules_saves::judge_save(total, ctx.dc, false)),
        )
    };

    // The outcome, offered.
    let outcome = result.map(|r| rules_saves::outcome(ctx.decl, r, &immune));
    if let Some(o) = &outcome {
        reasons.extend(o.reasons.iter().cloned());
    }
    let now = chrono::Utc::now().naive_utc();
    let save_id = existing.unwrap_or_else(Uuid::now_v7);
    let decl_value = serde_json::to_value(ctx.decl).ok();
    let reason_cells: Vec<Option<String>> = reasons.iter().cloned().map(Some).collect();
    let reminder_cells: Vec<Option<String>> =
        standing.reminders.iter().cloned().map(Some).collect();
    let ruling = outcome.as_ref().and_then(|o| o.ruling.clone());
    let outcome_str = result.map(SaveResult::as_str);
    let save = if existing.is_some() {
        sqlx::query_as!(
            SaveRecord,
            "UPDATE world_saves SET roll_id = $2, total = $3, status = $4, outcome = $5,
                 reasons = $6, reminders = $7, ruling = $8, updated_by = $9, updated_at = $10
             WHERE id = $1
             RETURNING id, world_id, scene_id, action_id, effect_id, cause, target_token_id,
                 ability, dc, roll_id, total, status, outcome,
                 reasons AS \"reasons: Vec<Option<String>>\", visibility, created_by, updated_by,
                 created_at, updated_at, source_name, ruling,
                 reminders AS \"reminders: Vec<Option<String>>\", decl, damage_rolled",
            save_id,
            roll_id,
            total,
            status,
            outcome_str,
            &reason_cells as &[Option<String>],
            &reminder_cells as &[Option<String>],
            ruling,
            ctx.user_id,
            now,
        )
        .fetch_one(&mut *conn)
        .await?
    } else {
        sqlx::query_as!(
            SaveRecord,
            "INSERT INTO world_saves (id, world_id, scene_id, action_id, effect_id, cause,
                 target_token_id, ability, dc, roll_id, total, status, outcome, reasons,
                 visibility, created_by, updated_by, created_at, updated_at, source_name, ruling,
                 reminders, decl, damage_rolled)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $16,
                 $17, $17, $18, $19, $20, $21, $22)
             RETURNING id, world_id, scene_id, action_id, effect_id, cause, target_token_id,
                 ability, dc, roll_id, total, status, outcome,
                 reasons AS \"reasons: Vec<Option<String>>\", visibility, created_by, updated_by,
                 created_at, updated_at, source_name, ruling,
                 reminders AS \"reminders: Vec<Option<String>>\", decl, damage_rolled",
            save_id,
            ctx.world_id,
            ctx.scene_id,
            ctx.action_id,
            ctx.effect_id,
            ctx.cause,
            target,
            ability,
            ctx.dc,
            roll_id,
            total,
            status,
            outcome_str,
            &reason_cells as &[Option<String>],
            ctx.visibility,
            ctx.user_id,
            now,
            ctx.source_name,
            ruling,
            &reminder_cells as &[Option<String>],
            decl_value,
            ctx.damage,
        )
        .fetch_one(&mut *conn)
        .await?
    };
    record_world_event_pg(
        &mut *conn,
        ctx.world_id,
        EVENT_CODE_SAVE_MADE,
        Some(serde_json::json!({ "saveId": save.id })),
        ctx.user_id,
    )
    .await
    .map_err(|_| FightRefusal::Failed("Failed to record the save".to_string()))?;

    let mut offers = Vec::new();
    if let (Some(result), Some(outcome)) = (result, outcome) {
        let target_linked = sqlx::query_scalar!(
            "SELECT linked FROM tokens WHERE token_id = $1 LIMIT 1",
            target
        )
        .fetch_one(&mut *conn)
        .await?;
        let base = |kind: &str| OfferRecord {
            id: Uuid::now_v7(),
            world_id: ctx.world_id,
            scene_id: ctx.scene_id,
            attack_id: None,
            target_token_id: target,
            target_linked,
            kind: kind.to_string(),
            amount: 0,
            status: OFFER_PENDING.to_string(),
            resolved_by: None,
            resolved_on_behalf: false,
            resolved_at: None,
            created_by: ctx.user_id,
            updated_by: ctx.user_id,
            created_at: now,
            updated_at: now,
            rolled_amount: None,
            parts: None,
            save_id: Some(save.id),
            effect_id: ctx.effect_id,
            condition_id: None,
            level: None,
        };
        if ctx.cause == CAUSE_REPEAT {
            // A repeated save ends the effect's conditions on this creature
            // on a success (R9).
            if result == SaveResult::Success
                && let (Some(effect), Some(actor)) = (ctx.effect_id, control.actor_id)
            {
                let held = sqlx::query_scalar!(
                    "SELECT condition_id FROM world_actor_conditions
                     WHERE actor_id = $1 AND source_key = $2 ORDER BY condition_id",
                    actor,
                    effect.to_string()
                )
                .fetch_all(&mut *conn)
                .await?;
                for condition in held {
                    offers.push(OfferRecord {
                        condition_id: Some(condition),
                        ..base(OFFER_CONDITION_END)
                    });
                }
            }
        } else if ctx.cause == CAUSE_CONCENTRATION {
            if result == SaveResult::Failure {
                offers.push(base(OFFER_EFFECT_END));
            }
        } else {
            if let Some(rolled) = ctx.damage {
                let applied = match outcome.damage {
                    DamageOutcome::Full => Some(rolled),
                    DamageOutcome::Half => Some(rolled / 2),
                    DamageOutcome::None => None,
                };
                if let Some(applied) = applied
                    && crate::combat::attack_hit::declares_hit_points_pg(
                        &mut *conn,
                        systems_dir,
                        Some(ctx.system_id),
                        target,
                    )
                    .await?
                {
                    offers.push(OfferRecord {
                        amount: applied,
                        rolled_amount: Some(rolled),
                        ..base(OFFER_DAMAGE)
                    });
                }
            }
            for condition in &outcome.conditions {
                offers.push(OfferRecord {
                    condition_id: Some(condition.clone()),
                    ..base(OFFER_CONDITION)
                });
            }
        }
        for offer in &offers {
            insert_offer_pg(&mut *conn, offer).await?;
        }
        // FR-041: auto-apply covers every offer kind for a creature no
        // player controls.
        if ctx.auto_apply && players.is_empty() {
            for offer in offers.iter_mut() {
                let mut savepoint = conn.begin().await?;
                match crate::combat::offers::apply_offer_pg(
                    &mut savepoint,
                    systems_dir,
                    offer,
                    ctx.user_id,
                )
                .await
                {
                    Ok(()) => {
                        sqlx::query!(
                            "UPDATE world_offers SET status = $2, resolved_at = $3 WHERE id = $1",
                            offer.id,
                            OFFER_APPLIED,
                            Some(now),
                        )
                        .execute(&mut *savepoint)
                        .await?;
                        savepoint.commit().await?;
                        offer.status = OFFER_APPLIED.to_string();
                        offer.resolved_at = Some(now);
                    }
                    Err(FightRefusal::Invalid(reason)) => {
                        savepoint.rollback().await?;
                        tracing::info!(offer_id = %offer.id, %reason, "auto-apply left an offer pending");
                    }
                    Err(other) => return Err(other),
                }
            }
        }
        for offer in &offers {
            let _ = record_world_event_pg(
                &mut *conn,
                ctx.world_id,
                EVENT_CODE_OFFER_CHANGED,
                Some(serde_json::json!({ "offerId": offer.id })),
                ctx.user_id,
            )
            .await;
        }
        for offer in &offers {
            crate::rules::metrics::offer(&offer.kind, "made");
        }
    }
    Ok((save, offers))
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

// The saves that wait (a player's roll, a Game Master's modifier) and what a
// scene's saves show to whom: `save_later.rs`, to keep this file readable.
#[path = "save_later.rs"]
mod later;
pub(crate) use later::sheet_value_pg;
pub use later::{answer_save_modifier_pg, may_roll_pg, roll_save_pg, scene_saves_pg};
