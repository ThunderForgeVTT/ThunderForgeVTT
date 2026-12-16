//! Spec 109 (T022): sqlx twins of the Area D combat helpers a token's move
//! and size go through.
//!
//! Each function is a copy, query for query, of the Diesel function named in
//! its doc. A token move spends movement inside the move's own transaction,
//! so the spend has to run on the move's sqlx connection, not the Diesel
//! original's. Area D adds its own twins when it converts; Phase 5 (T031)
//! points these callers at them and deletes this file.

use std::collections::{HashMap, HashSet};

use sqlx::{Connection as _, PgConnection};
use thunderforge_canvas_core::Vec2;
use thunderforge_canvas_core::grid::Footprint;
use thunderforge_combat::budget::move_cost;
use uuid::Uuid;

use crate::auth::npc_visibility::{SeenActor, player_may_read_token_name};
use crate::combat::manifest::{combat_for_system, slot_key, turn_budget_for_system};
use crate::combat::records::KIND_LAIR;
use crate::combat::size::{DEFAULT_FOOTPRINT, footprint_from};
use crate::combat::turn::TurnCheck;
use crate::models::{ActorSystemData, Combatant};
use crate::world_events::{EVENT_CODE_COMBAT_CHANGED, record_world_event_pg};

// ---------------------------------------------------------------------------
// auth::npc_visibility
// ---------------------------------------------------------------------------

/// `auth::npc_visibility::readable_token_names_sync`.
pub(crate) async fn readable_token_names(
    conn: &mut PgConnection,
    token_ids: &[Uuid],
) -> Result<HashSet<Uuid>, sqlx::Error> {
    if token_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let rows = sqlx::query!(
        r#"SELECT t.token_id AS "token_id!", t.name_visible_to_players AS "name_visible_to_players!",
                  a.is_npc AS "is_npc?", a.visible_to_players AS "visible_to_players?"
           FROM tokens t LEFT JOIN world_actors a ON a.id = t.actor_id
           WHERE t.token_id = ANY($1)"#,
        token_ids
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            let actor = match (row.is_npc, row.visible_to_players) {
                (Some(is_npc), Some(visible_to_players)) => Some(SeenActor {
                    is_npc,
                    visible_to_players,
                }),
                _ => None,
            };
            player_may_read_token_name(row.name_visible_to_players, actor)
        })
        .map(|row| row.token_id)
        .collect())
}

// ---------------------------------------------------------------------------
// combat::turn
// ---------------------------------------------------------------------------

/// `combat::turn::running_combat`.
async fn running_combat(
    conn: &mut PgConnection,
    world_id: Uuid,
    scene_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM world_combats
         WHERE world_id = $1 AND ended_at IS NULL AND (scene_id IS NULL OR scene_id = $2)
         LIMIT 1",
        world_id,
        scene_id,
    )
    .fetch_optional(&mut *conn)
    .await
}

async fn combatants_of(
    conn: &mut PgConnection,
    combat_id: Uuid,
) -> Result<Vec<Combatant>, sqlx::Error> {
    sqlx::query_as!(
        Combatant,
        "SELECT id, combat_id, actor_id, token_id, label, initiative, tiebreak, is_npc,
                active, created_at, updated_at, downed_by, kind
         FROM world_combatants WHERE combat_id = $1",
        combat_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// `combat::turn::turn_check`.
pub(crate) async fn turn_check(
    conn: &mut PgConnection,
    scene_id: Uuid,
    acting_token_id: Uuid,
    user_id: Uuid,
    is_admin: bool,
) -> Result<TurnCheck, sqlx::Error> {
    let permitted = TurnCheck {
        allowed: true,
        active_label: None,
    };
    let Some(world_id) = crate::world::twins::world_of_scene(conn, scene_id).await? else {
        return Ok(permitted);
    };
    let caller = crate::world::twins::actor_in_world(conn, user_id, is_admin, world_id).await;
    if caller.runs_the_world() {
        return Ok(permitted);
    }
    let combat = sqlx::query!(
        "SELECT id, active_combatant_id FROM world_combats
         WHERE world_id = $1 AND ended_at IS NULL AND (scene_id IS NULL OR scene_id = $2)
         LIMIT 1",
        world_id,
        scene_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some((combat_id, Some(active_id))) = combat.map(|row| (row.id, row.active_combatant_id))
    else {
        return Ok(permitted);
    };
    let Some(actor_id) = sqlx::query_scalar!(
        "SELECT actor_id FROM tokens WHERE token_id = $1 LIMIT 1",
        acting_token_id
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(permitted);
    };
    let combatants = combatants_of(conn, combat_id).await?;
    let Some(active) =
        thunderforge_combat::turn::held_by(&combatants, active_id, acting_token_id, actor_id)
    else {
        return Ok(permitted);
    };
    let hidden = match active.token_id {
        Some(token) => !readable_token_names(conn, &[token]).await?.contains(&token),
        None => false,
    };
    let label = if hidden {
        crate::graphql::mutations_combat::UNKNOWN_COMBATANT.to_string()
    } else {
        active.label.clone()
    };
    Ok(TurnCheck {
        allowed: false,
        active_label: Some(label),
    })
}

// ---------------------------------------------------------------------------
// combat::size
// ---------------------------------------------------------------------------

struct TokenRow {
    token_id: Uuid,
    actor_id: Option<Uuid>,
    linked: bool,
    system_data: Option<serde_json::Value>,
}

/// `combat::size::footprints_in_scene`.
pub(crate) async fn footprints_in_scene(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
) -> Result<HashMap<Uuid, f32>, sqlx::Error> {
    let rows = sqlx::query_as!(
        TokenRow,
        "SELECT token_id, actor_id, linked, system_data FROM tokens WHERE scene_id = $1",
        scene_id
    )
    .fetch_all(&mut *conn)
    .await?;
    resolve_rows(conn, systems_dir, scene_id, rows).await
}

/// `combat::size::footprints_of`.
async fn footprints_of(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    token_ids: &[Uuid],
) -> Result<HashMap<Uuid, f32>, sqlx::Error> {
    let rows = sqlx::query_as!(
        TokenRow,
        "SELECT token_id, actor_id, linked, system_data FROM tokens
         WHERE scene_id = $1 AND token_id = ANY($2)",
        scene_id,
        token_ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    resolve_rows(conn, systems_dir, scene_id, rows).await
}

async fn sheets_of(
    conn: &mut PgConnection,
    actor_ids: &[Uuid],
) -> Result<Vec<ActorSystemData>, sqlx::Error> {
    sqlx::query_as!(
        ActorSystemData,
        "SELECT id, actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                trait_data, spell_data, created_by, updated_by, created_at, updated_at
         FROM world_actor_system_data WHERE actor_id = ANY($1)",
        actor_ids
    )
    .fetch_all(&mut *conn)
    .await
}

async fn resolve_rows(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    rows: Vec<TokenRow>,
) -> Result<HashMap<Uuid, f32>, sqlx::Error> {
    let mut out: HashMap<Uuid, f32> = rows
        .iter()
        .map(|row| (row.token_id, DEFAULT_FOOTPRINT))
        .collect();

    let world_system: Option<String> = sqlx::query_scalar!(
        "SELECT w.game_system_id FROM scenes s JOIN worlds w ON w.id = s.world_id
         WHERE s.scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten();

    let actor_ids: Vec<Uuid> = rows.iter().filter_map(|row| row.actor_id).collect();
    if actor_ids.is_empty() {
        return Ok(out);
    }
    let actor_systems: HashMap<Uuid, Option<String>> = sqlx::query!(
        "SELECT id, game_system_id FROM world_actors WHERE id = ANY($1)",
        &actor_ids
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.id, row.game_system_id))
    .collect();
    let sheets = sheets_of(conn, &actor_ids).await?;

    for row in rows {
        let Some(actor_id) = row.actor_id else {
            continue;
        };
        let Some(system_id) = actor_systems
            .get(&actor_id)
            .cloned()
            .flatten()
            .or_else(|| world_system.clone())
        else {
            continue;
        };
        let combat = combat_for_system(systems_dir, &system_id);
        let Some(sizes) = combat.sizes.as_ref() else {
            continue;
        };
        let key = slot_key(&sizes.source.slot);
        let footprint = if key == "resource_data" && !row.linked {
            footprint_from(sizes, row.system_data.as_ref())
        } else {
            let sheet = sheets
                .iter()
                .filter(|sheet| sheet.actor_id == actor_id)
                .max_by_key(|sheet| sheet.game_system_id == system_id);
            let slot = sheet.and_then(|sheet| crate::combat::hit_points::slot_column(sheet, &key));
            footprint_from(sizes, slot.as_ref())
        };
        out.insert(row.token_id, footprint);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// combat::budget (the movement half) and mutations_combat::touch_and_broadcast
// ---------------------------------------------------------------------------

/// `combat::budget::combatant_of_token`.
async fn combatant_of_token(
    conn: &mut PgConnection,
    scene_id: Uuid,
    token_id: Uuid,
) -> Result<Option<(Uuid, Combatant)>, sqlx::Error> {
    let Some(world_id) = crate::world::twins::world_of_scene(conn, scene_id).await? else {
        return Ok(None);
    };
    let Some(combat_id) = running_combat(conn, world_id, scene_id).await? else {
        return Ok(None);
    };
    let actor_id = sqlx::query_scalar!(
        "SELECT actor_id FROM tokens WHERE token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten();
    let combatants = combatants_of(conn, combat_id).await?;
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

/// `combat::budget::world_system`.
async fn world_system(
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

/// `combat::budget::spend`, for movement (the only spend a move makes).
async fn spend_movement(
    conn: &mut PgConnection,
    combatant_id: Uuid,
    distance: f64,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    // `create_for`: a budget row, nothing spent; a second call is harmless.
    sqlx::query!(
        "INSERT INTO world_combatant_budgets (combatant_id, created_by, updated_by)
         VALUES ($1, $2, $2) ON CONFLICT (combatant_id) DO NOTHING",
        combatant_id,
        user_id,
    )
    .execute(&mut *conn)
    .await?;
    let now = chrono::Utc::now().naive_utc();
    sqlx::query_scalar!(
        "UPDATE world_combatant_budgets
         SET movement_spent = movement_spent + $2, updated_by = $3, updated_at = $4
         WHERE combatant_id = $1 RETURNING combatant_id",
        combatant_id,
        distance.max(0.0),
        user_id,
        now,
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(())
}

/// `graphql::mutations_combat::touch_and_broadcast`.
async fn touch(
    conn: &mut PgConnection,
    world_id: Uuid,
    combat_id: Uuid,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE world_combats SET updated_at = $2 WHERE id = $1",
        combat_id,
        chrono::Utc::now().naive_utc(),
    )
    .execute(&mut *conn)
    .await
    .map_err(|e| sqlx::Error::Protocol(format!("Failed to touch combat: {e}")))?;
    let _ = record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_COMBAT_CHANGED,
        Some(serde_json::json!({ "combatId": combat_id })),
        user_id,
    )
    .await;
    Ok(())
}

/// `combat::budget::spend_for_move`.
#[allow(clippy::too_many_arguments)]
async fn spend_for_move(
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
    let Some((world_id, combatant)) = combatant_of_token(conn, scene_id, token_id).await? else {
        return Ok(None);
    };
    let Some(system_id) = world_system(conn, world_id).await? else {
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
    let footprint = footprints_of(conn, systems_dir, scene_id, &[token_id])
        .await?
        .get(&token_id)
        .copied()
        .unwrap_or(DEFAULT_FOOTPRINT);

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
    spend_movement(conn, combatant.id, distance, user_id).await?;
    touch(conn, world_id, combatant.combat_id, user_id).await?;
    Ok(Some(distance))
}

/// `combat::budget::spend_for_move_logged`: in a transaction of its own (a
/// savepoint when the caller is already in one), and a budget that cannot
/// be recorded is logged while the move stands.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn spend_for_move_logged(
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
        let spent = spend_for_move(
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
