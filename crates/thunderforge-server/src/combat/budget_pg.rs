//! The budget's reads and writes.

use std::collections::HashMap;

use sqlx::{Connection as _, PgConnection};
use thunderforge_canvas_core::Vec2;
use thunderforge_canvas_core::grid::Footprint;
use thunderforge_canvas_core::movement_budget::speeds_from;
use thunderforge_combat::budget::{flags_after_spend, flags_before_spend};
use uuid::Uuid;

use super::{BudgetRow, Spend, TurnBudget, move_cost, resolve};
use crate::combat::attack::ActionCost;
use crate::combat::manifest::turn_budget_for_system;
use crate::combat::records::KIND_LAIR;
use crate::models::{ActorSystemData, Combatant};

/// A budget for a new combatant, nothing spent. A second call is harmless.
pub async fn create_for_pg(
    conn: &mut PgConnection,
    combatant_id: Uuid,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO world_combatant_budgets (combatant_id, created_by, updated_by)
         VALUES ($1, $2, $2) ON CONFLICT (combatant_id) DO NOTHING",
        combatant_id,
        user_id,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Record a spend. Never refused and never capped (C9): the row is created if
/// it is missing, and the line goes as far past its allowance as it is taken.
pub async fn spend_pg(
    conn: &mut PgConnection,
    combatant_id: Uuid,
    what: Spend,
    user_id: Uuid,
) -> Result<BudgetRow, sqlx::Error> {
    create_for_pg(conn, combatant_id, user_id).await?;
    let now = chrono::Utc::now().naive_utc();
    match what {
        Spend::Action => {
            sqlx::query_as!(
                BudgetRow,
                "UPDATE world_combatant_budgets
                 SET action_spent = action_spent + 1, updated_by = $2, updated_at = $3
                 WHERE combatant_id = $1
                 RETURNING combatant_id, action_spent, bonus_action_spent, reaction_spent,
                           movement_spent, legendary_per_round, legendary_remaining",
                combatant_id,
                user_id,
                now,
            )
            .fetch_one(&mut *conn)
            .await
        }
        Spend::BonusAction => {
            sqlx::query_as!(
                BudgetRow,
                "UPDATE world_combatant_budgets
                 SET bonus_action_spent = bonus_action_spent + 1, updated_by = $2, updated_at = $3
                 WHERE combatant_id = $1
                 RETURNING combatant_id, action_spent, bonus_action_spent, reaction_spent,
                           movement_spent, legendary_per_round, legendary_remaining",
                combatant_id,
                user_id,
                now,
            )
            .fetch_one(&mut *conn)
            .await
        }
        Spend::Reaction => {
            sqlx::query_as!(
                BudgetRow,
                "UPDATE world_combatant_budgets
                 SET reaction_spent = reaction_spent + 1, updated_by = $2, updated_at = $3
                 WHERE combatant_id = $1
                 RETURNING combatant_id, action_spent, bonus_action_spent, reaction_spent,
                           movement_spent, legendary_per_round, legendary_remaining",
                combatant_id,
                user_id,
                now,
            )
            .fetch_one(&mut *conn)
            .await
        }
        Spend::Movement(distance) => {
            sqlx::query_as!(
                BudgetRow,
                "UPDATE world_combatant_budgets
                 SET movement_spent = movement_spent + $4, updated_by = $2, updated_at = $3
                 WHERE combatant_id = $1
                 RETURNING combatant_id, action_spent, bonus_action_spent, reaction_spent,
                           movement_spent, legendary_per_round, legendary_remaining",
                combatant_id,
                user_id,
                now,
                distance.max(0.0),
            )
            .fetch_one(&mut *conn)
            .await
        }
        // A creature with no pool (NULL) keeps none: NULL - n is NULL.
        Spend::Legendary(cost) => {
            sqlx::query_as!(
                BudgetRow,
                "UPDATE world_combatant_budgets
                 SET legendary_remaining = legendary_remaining - $4, updated_by = $2,
                     updated_at = $3
                 WHERE combatant_id = $1
                 RETURNING combatant_id, action_spent, bonus_action_spent, reaction_spent,
                           movement_spent, legendary_per_round, legendary_remaining",
                combatant_id,
                user_id,
                now,
                cost,
            )
            .fetch_one(&mut *conn)
            .await
        }
    }
}

/// The start of `combatant_id`'s turn: its action, bonus action, reaction and
/// movement come back, and its legendary actions refill to what it has each
/// round (a creature with none keeps none). Nobody else's budget is touched.
pub async fn start_turn_pg(
    conn: &mut PgConnection,
    combatant_id: Uuid,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    create_for_pg(conn, combatant_id, user_id).await?;
    sqlx::query!(
        "UPDATE world_combatant_budgets
         SET action_spent = 0, bonus_action_spent = 0, reaction_spent = 0,
             movement_spent = 0, legendary_remaining = legendary_per_round,
             updated_by = $2, updated_at = $3
         WHERE combatant_id = $1",
        combatant_id,
        user_id,
        chrono::Utc::now().naive_utc(),
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The world's system, if it has one.
pub(crate) async fn world_system_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    Ok(sqlx::query_scalar!(
        "SELECT game_system_id FROM worlds WHERE id = $1 LIMIT 1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten())
}

/// Each combatant's speed for the budget's movement type, in system units:
/// read from its creature's sheet — the token's actor (a copy reads its NPC's),
/// else the combatant's own actor — through the pack's `movement` block, whose
/// declared default stands in for a sheet that says nothing. Spec 126 (R5):
/// then under the creature's conditions, with the ones that changed it.
async fn speeds_for_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    system_id: &str,
    speed_kind: &str,
    combatants: &[Combatant],
) -> Result<HashMap<Uuid, (f64, Vec<String>)>, sqlx::Error> {
    let declarations = crate::attributes::movement_declarations_for_system(systems_dir, system_id);
    let token_ids: Vec<Uuid> = combatants.iter().filter_map(|c| c.token_id).collect();
    let token_actors: HashMap<Uuid, Option<Uuid>> = if token_ids.is_empty() {
        HashMap::new()
    } else {
        sqlx::query!(
            "SELECT token_id, actor_id FROM tokens WHERE token_id = ANY($1)",
            &token_ids
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|row| (row.token_id, row.actor_id))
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
        sqlx::query_as!(
            ActorSystemData,
            "SELECT id, actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                    trait_data, spell_data, created_by, updated_by, created_at, updated_at
             FROM world_actor_system_data WHERE actor_id = ANY($1)",
            &actor_ids
        )
        .fetch_all(&mut *conn)
        .await?
    };
    let conditions =
        crate::actor_conditions::effective_by_actors_pg(conn, systems_dir, &actor_ids).await?;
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
            match actor_of(c).and_then(|actor| conditions.get(&actor)) {
                Some(held) => {
                    let base = speed.max(0.0).round() as u32;
                    let under = thunderforge_rules::conditions::speed(held, base);
                    if under.reasons.is_empty() {
                        (c.id, (speed as f64, Vec::new()))
                    } else {
                        (c.id, (f64::from(under.speed), under.reasons))
                    }
                }
                None => (c.id, (speed as f64, Vec::new())),
            }
        })
        .collect())
}

/// Every combatant's budget, resolved, for the tracker. Empty when the
/// world's system declares no budget: a ruleset without a turn economy is not
/// given one (FR-031's rule for rounds, again).
pub async fn budgets_for_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    world_id: Uuid,
    combatants: &[Combatant],
) -> Result<HashMap<Uuid, TurnBudget>, sqlx::Error> {
    let Some(system_id) = world_system_pg(conn, world_id).await? else {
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
    let rows: HashMap<Uuid, BudgetRow> = sqlx::query_as!(
        BudgetRow,
        "SELECT combatant_id, action_spent, bonus_action_spent, reaction_spent,
                movement_spent, legendary_per_round, legendary_remaining
         FROM world_combatant_budgets WHERE combatant_id = ANY($1)",
        &ids
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.combatant_id, row))
    .collect();
    let unit = crate::vision_profiles::vision_declaration_for_system(systems_dir, &system_id)
        .grid_units()
        .label;
    let speeds = match declared.movement.as_ref() {
        Some(movement) => {
            speeds_for_pg(conn, systems_dir, &system_id, &movement.speed, combatants).await?
        }
        None => HashMap::new(),
    };
    Ok(combatants
        .iter()
        .map(|c| {
            let row = rows
                .get(&c.id)
                .cloned()
                .unwrap_or_else(|| BudgetRow::fresh(c.id));
            let (speed, reasons) = speeds.get(&c.id).cloned().unwrap_or((0.0, Vec::new()));
            let mut budget = resolve(&declared, speed, &row, &unit);
            budget.movement_reasons = reasons;
            (c.id, budget)
        })
        .collect())
}

/// The combatant a token acts as in the running combat in its scene: by
/// token, else a token-less combatant for the token's actor (as the turn check
/// finds it). `None` when no combat is running there, or the token is not in
/// it.
///
/// The fallback is taken only when it is unambiguous: exactly one token-less
/// creature combatant for that actor. Two of them (the same NPC added twice
/// from the actor list) could be either, and a spend — a legendary action
/// above all, whose pool is per creature — must not land on the wrong row, so
/// neither is spent. A lair is never a token's combatant.
pub async fn combatant_of_token_pg(
    conn: &mut PgConnection,
    scene_id: Uuid,
    token_id: Uuid,
) -> Result<Option<(Uuid, Combatant)>, sqlx::Error> {
    let Some(world_id) = sqlx::query_scalar!(
        "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let Some((combat_id, _)) =
        crate::combat::turn::running_combat_pg(conn, world_id, scene_id).await?
    else {
        return Ok(None);
    };
    let actor_id = sqlx::query_scalar!(
        "SELECT actor_id FROM tokens WHERE token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten();
    let combatants = crate::combat::turn::combatants_of_pg(conn, combat_id).await?;
    let by_token = combatants.iter().find(|c| c.token_id == Some(token_id));
    let by_actor = || {
        let mut rows = combatants.iter().filter(|c| {
            c.kind != KIND_LAIR
                && c.token_id.is_none()
                && actor_id.is_some()
                && c.actor_id == actor_id
        });
        match (rows.next(), rows.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    };
    Ok(by_token.or_else(by_actor).cloned().map(|c| (world_id, c)))
}

async fn budget_of_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    world_id: Uuid,
    combatant: &Combatant,
) -> Result<Option<TurnBudget>, sqlx::Error> {
    Ok(
        budgets_for_pg(conn, systems_dir, world_id, std::slice::from_ref(combatant))
            .await?
            .remove(&combatant.id),
    )
}

/// What an attack spends, spent against the attacker's combatant in the
/// running combat in its scene. Returns the flags the spend puts on every
/// part: `overspent` when the line it spent is now past its allowance, and
/// `legendary_on_own_turn` for a legendary action taken on the creature's own
/// turn. Never refuses (C9, FR-051).
///
/// Called once per `makeAttack`, however many parts a multiattack makes: one
/// action (FR-044), one legendary cost.
#[allow(clippy::too_many_arguments)]
pub async fn spend_for_attack_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    attacker_token_id: Uuid,
    cost: ActionCost,
    legendary_cost: i32,
    user_id: Uuid,
) -> Result<Vec<&'static str>, sqlx::Error> {
    let Some(what) = Spend::for_attack(cost, legendary_cost) else {
        return Ok(Vec::new());
    };
    let Some((world_id, combatant)) =
        combatant_of_token_pg(conn, scene_id, attacker_token_id).await?
    else {
        return Ok(Vec::new());
    };
    spend_pg(conn, combatant.id, what, user_id).await?;
    touch_pg(conn, world_id, combatant.combat_id, user_id).await?;
    let Some(budget) = budget_of_pg(conn, systems_dir, world_id, &combatant).await? else {
        return Ok(Vec::new());
    };
    let own_turn = what.is_legendary() && is_own_turn_pg(conn, &combatant).await?;
    Ok(flags_after_spend(&budget, what, own_turn))
}

/// The flags an attack of this cost would be given, for the warning before it
/// is rolled: `overspent` when one more would go past, and
/// `legendary_on_own_turn`. Writes nothing.
pub async fn attack_would_flag_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    attacker_token_id: Uuid,
    cost: ActionCost,
    legendary_cost: i32,
) -> Result<Vec<&'static str>, sqlx::Error> {
    let Some(what) = Spend::for_attack(cost, legendary_cost) else {
        return Ok(Vec::new());
    };
    let Some((world_id, combatant)) =
        combatant_of_token_pg(conn, scene_id, attacker_token_id).await?
    else {
        return Ok(Vec::new());
    };
    let Some(budget) = budget_of_pg(conn, systems_dir, world_id, &combatant).await? else {
        return Ok(Vec::new());
    };
    let own_turn = what.is_legendary() && is_own_turn_pg(conn, &combatant).await?;
    Ok(flags_before_spend(&budget, what, own_turn))
}

async fn is_own_turn_pg(
    conn: &mut PgConnection,
    combatant: &Combatant,
) -> Result<bool, sqlx::Error> {
    let active = sqlx::query_scalar!(
        "SELECT active_combatant_id FROM world_combats WHERE id = $1",
        combatant.combat_id
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(active == Some(combatant.id))
}

/// A budget changed: the tracker is re-read on every seat (event 18).
async fn touch_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    combat_id: Uuid,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    crate::graphql::mutations_combat::touch_and_broadcast_pg(conn, combat_id, world_id, user_id)
        .await
        .map_err(sqlx::Error::Protocol)
}

/// A committed move spends its cost against the token's combatant, when the
/// token is a combatant in a running combat in its scene. Whoever moved it.
/// Returns what was spent. Never refuses (C9).
#[allow(clippy::too_many_arguments)]
pub async fn spend_for_move_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    token_id: Uuid,
    from: (f64, f64),
    route: Option<&[(f64, f64)]>,
    to: (f64, f64),
    user_id: Uuid,
) -> Result<Option<f64>, sqlx::Error> {
    if from == to && route.is_none_or(|r| r.is_empty()) {
        return Ok(None);
    }
    let Some((world_id, combatant)) = combatant_of_token_pg(conn, scene_id, token_id).await? else {
        return Ok(None);
    };
    let Some(system_id) = world_system_pg(conn, world_id).await? else {
        return Ok(None);
    };
    let Some(declared) = turn_budget_for_system(systems_dir, &system_id) else {
        return Ok(None);
    };
    let Some(movement) = declared.movement else {
        return Ok(None);
    };

    let scene = sqlx::query!(
        "SELECT grid_type, grid_size, width, height FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_one(&mut *conn)
    .await?;
    let grid = crate::combat::reach::scene_grid(
        &scene.grid_type,
        scene.grid_size,
        scene.width,
        scene.height,
    );
    let units =
        crate::vision_profiles::vision_declaration_for_system(systems_dir, &system_id).grid_units();
    let footprint = crate::combat::size::footprints_of_pg(conn, systems_dir, scene_id, &[token_id])
        .await?
        .get(&token_id)
        .copied()
        .unwrap_or(crate::combat::size::DEFAULT_FOOTPRINT);

    let point = |(x, y): (f64, f64)| Vec2::new(x as f32, y as f32);
    let route: Vec<Vec2> = route
        .unwrap_or_default()
        .iter()
        .copied()
        .map(point)
        .collect();
    let distance = move_cost(
        &grid,
        &units,
        Footprint::new(footprint),
        &movement.speed,
        point(from),
        &route,
        point(to),
    );
    if distance <= 0.0 {
        return Ok(None);
    }
    spend_pg(conn, combatant.id, Spend::Movement(distance), user_id).await?;
    touch_pg(conn, world_id, combatant.combat_id, user_id).await?;
    Ok(Some(distance))
}

/// [`spend_for_move`] for a caller whose move has already been written: a
/// budget that cannot be recorded is logged, and the move stands. The
/// tracker is a record of the fight, never a reason a creature did not move.
#[allow(clippy::too_many_arguments)]
pub async fn spend_for_move_logged_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    token_id: Uuid,
    from: (f64, f64),
    route: Option<&[(f64, f64)]>,
    to: (f64, f64),
    user_id: Uuid,
) {
    let spent: Result<Option<f64>, sqlx::Error> = async {
        let mut tx = conn.begin().await?;
        let spent = spend_for_move_pg(
            &mut tx,
            systems_dir,
            scene_id,
            token_id,
            from,
            route,
            to,
            user_id,
        )
        .await?;
        tx.commit().await?;
        Ok(spent)
    }
    .await;
    if let Err(error) = spent {
        tracing::warn!(%token_id, %error, "a move's movement was not recorded");
    }
}
