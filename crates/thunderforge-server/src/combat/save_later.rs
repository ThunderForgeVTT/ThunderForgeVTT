//! Spec 126 (R7, FR-014): saves that wait for a roll or a modifier, and what
//! a scene's saves show to whom. Split from `save.rs` for length.

use rand::Rng;
use serde_json::Value;
use sqlx::Connection as _;
use thunderforge_rules::block::{DcRule, Outcome, SaveDecl};
use thunderforge_rules::conditions::EffectiveConditions;
use uuid::Uuid;

use super::{
    NO_SAVES, SAVE_AWAITING, SAVE_NEEDS_MODIFIER, SAVE_NOT_ASKING, SAVE_NOT_AWAITING, SaveContext,
    SaveRecord, SaveResolved, Settle, save_pg, settle_target_pg, world_rules_pg,
};
use crate::combat::attack::FightRefusal;
use crate::combat::controllers::{may_move_pg, token_control_pg};
use crate::play_pause::gate::refuse_if_paused_pg;

/// Settle a stored save that waits (`rollSave` / `answerSaveModifier`).
async fn settle_later_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    save_id: Uuid,
    settle: Settle,
    rng: &mut R,
) -> Result<SaveResolved, FightRefusal> {
    let not_there = || FightRefusal::NotFound("That save is not there".to_string());
    let world_id = sqlx::query_scalar!("SELECT world_id FROM world_saves WHERE id = $1", save_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(not_there)?;
    refuse_if_paused_pg(&mut *conn, world_id)
        .await
        .map_err(FightRefusal::Paused)?;
    let world = world_rules_pg(&mut *conn, systems_dir, world_id).await?;
    let saves = world
        .rules
        .saves
        .clone()
        .ok_or_else(|| FightRefusal::Invalid(NO_SAVES.to_string()))?;

    let mut tx = conn.begin().await?;
    sqlx::query_scalar!(
        "SELECT id FROM world_saves WHERE id = $1 FOR UPDATE",
        save_id
    )
    .fetch_one(&mut *tx)
    .await?;
    let save = save_pg(&mut tx, save_id).await?.ok_or_else(not_there)?;
    let runs_the_world =
        crate::auth::world_membership::actor_in_world_pg(&mut tx, user_id, is_admin, world_id)
            .await
            .runs_the_world();
    match settle {
        Settle::Modifier(_) => {
            if !runs_the_world {
                return Err(FightRefusal::NotControlled);
            }
            if save.status != SAVE_NEEDS_MODIFIER {
                return Err(FightRefusal::Invalid(SAVE_NOT_ASKING.to_string()));
            }
        }
        _ => {
            let control = token_control_pg(&mut tx, save.target_token_id)
                .await?
                .ok_or_else(not_there)?;
            if !runs_the_world && !may_move_pg(&mut tx, user_id, is_admin, &control).await? {
                return Err(FightRefusal::NotControlled);
            }
            if save.status != SAVE_AWAITING {
                return Err(FightRefusal::Invalid(SAVE_NOT_AWAITING.to_string()));
            }
        }
    }
    let decl: SaveDecl = save
        .decl
        .clone()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_else(|| SaveDecl {
            ability: save.ability.clone(),
            dc: DcRule::Fixed { fixed: save.dc },
            on_fail: Outcome::default(),
            on_success: Outcome::default(),
        });
    let actor = sqlx::query_scalar!(
        "SELECT actor_id FROM tokens WHERE token_id = $1",
        save.target_token_id
    )
    .fetch_one(&mut *tx)
    .await?;
    let in_force = match actor {
        Some(actor) => {
            crate::actor_conditions::effective_by_actors_pg(&mut tx, systems_dir, &[actor])
                .await?
                .remove(&actor)
                .unwrap_or_default()
        }
        None => EffectiveConditions::default(),
    };
    let source_name = save
        .source_name
        .clone()
        .unwrap_or_else(|| "Saving throw".to_string());
    let ctx = SaveContext {
        world_id,
        scene_id: save.scene_id,
        system_id: &world.system_id,
        saves: &saves,
        rules: &world.rules,
        decl: &decl,
        dc: save.dc,
        cause: &save.cause,
        source_name: &source_name,
        effect_id: save.effect_id,
        action_id: save.action_id,
        visibility: &save.visibility,
        damage: save.damage_rolled,
        user_id,
        auto_apply: world.auto_apply,
        players_roll: world.players_roll,
    };
    let (save, offers) = settle_target_pg(
        &mut tx,
        systems_dir,
        &ctx,
        save.target_token_id,
        Some(save.id),
        &in_force,
        settle,
        rng,
    )
    .await?;
    tx.commit().await?;
    Ok(SaveResolved { save, offers })
}

/// A player rolls their own save (R7); a Game Master may for them.
pub async fn roll_save_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    save_id: Uuid,
    rng: &mut R,
) -> Result<SaveResolved, FightRefusal> {
    settle_later_pg(
        conn,
        systems_dir,
        user_id,
        is_admin,
        save_id,
        Settle::Roll,
        rng,
    )
    .await
}

/// A Game Master gives the modifier for a target with none (edge case).
pub async fn answer_save_modifier_pg<R: Rng + Send>(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    save_id: Uuid,
    modifier: i32,
    rng: &mut R,
) -> Result<SaveResolved, FightRefusal> {
    settle_later_pg(
        conn,
        systems_dir,
        user_id,
        is_admin,
        save_id,
        Settle::Modifier(modifier),
        rng,
    )
    .await
}

/// A scene's saves, newest first, as `viewer` may see them (FR-014): a Game
/// Master sees all; others never a `gm_only` save, and a `gm_eyes` one only
/// for a creature they control.
pub async fn scene_saves_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Uuid,
    is_admin: bool,
    scene_id: Uuid,
    before: Option<chrono::NaiveDateTime>,
) -> Result<Vec<SaveRecord>, sqlx::Error> {
    let rows = sqlx::query_as!(
        SaveRecord,
        "SELECT id, world_id, scene_id, action_id, effect_id, cause, target_token_id, ability, dc,
                roll_id, total, status, outcome, reasons AS \"reasons: Vec<Option<String>>\",
                visibility, created_by, updated_by, created_at, updated_at, source_name, ruling,
                reminders AS \"reminders: Vec<Option<String>>\", decl, damage_rolled
         FROM world_saves
         WHERE scene_id = $1 AND ($2::timestamp IS NULL OR created_at < $2)
         ORDER BY created_at DESC, id DESC LIMIT 50",
        scene_id,
        before,
    )
    .fetch_all(&mut *conn)
    .await?;
    let Some(world_id) = rows.first().map(|r| r.world_id) else {
        return Ok(rows);
    };
    if crate::auth::world_membership::actor_in_world_pg(&mut *conn, viewer, is_admin, world_id)
        .await
        .runs_the_world()
    {
        return Ok(rows);
    }
    let mut out = Vec::new();
    for row in rows {
        match row.visibility.as_str() {
            "gm_only" => {}
            "gm_eyes" => {
                if let Some(control) = token_control_pg(&mut *conn, row.target_token_id).await?
                    && may_move_pg(&mut *conn, viewer, is_admin, &control).await?
                {
                    out.push(row);
                }
            }
            _ => out.push(row),
        }
    }
    Ok(out)
}

/// Whether `viewer` may roll this save now.
pub async fn may_roll_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Uuid,
    is_admin: bool,
    save: &SaveRecord,
) -> Result<bool, sqlx::Error> {
    if save.status != SAVE_AWAITING {
        return Ok(false);
    }
    if crate::auth::world_membership::actor_in_world_pg(&mut *conn, viewer, is_admin, save.world_id)
        .await
        .runs_the_world()
    {
        return Ok(true);
    }
    match token_control_pg(&mut *conn, save.target_token_id).await? {
        Some(control) => may_move_pg(conn, viewer, is_admin, &control).await,
        None => Ok(false),
    }
}

/// An actor's sheet as one object keyed by slot (`ability_data`, …), the
/// shape `read_field_path` reads.
pub(crate) async fn sheet_value_pg(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
) -> Result<(Value, crate::declared_values::ActorSlots), sqlx::Error> {
    let row = sqlx::query!(
        "SELECT ability_data, resource_data, proficiency_data, trait_data, spell_data
         FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok((Value::Object(Default::default()), Default::default()));
    };
    let mut map = serde_json::Map::new();
    for (key, value) in [
        ("ability_data", &row.ability_data),
        ("resource_data", &row.resource_data),
        ("proficiency_data", &row.proficiency_data),
        ("trait_data", &row.trait_data),
        ("spell_data", &row.spell_data),
    ] {
        if let Some(value) = value {
            map.insert(key.to_string(), value.clone());
        }
    }
    Ok((
        Value::Object(map),
        crate::declared_values::ActorSlots {
            ability_data: row.ability_data,
            resource_data: row.resource_data,
            proficiency_data: row.proficiency_data,
            trait_data: row.trait_data,
        },
    ))
}
