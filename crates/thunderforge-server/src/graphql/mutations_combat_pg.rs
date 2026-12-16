//! Spec 109: the tracker's shared helpers through sqlx, beside the Diesel
//! ones in the parent module until those go (T035). The Diesel originals stay
//! for callers outside this area (`auth::npc_visibility_tests`) and for
//! `combat::budget`'s Diesel path.

use sqlx::PgConnection;
use uuid::Uuid;

use super::{GraphQLCombat, GraphQLCombatant, UNKNOWN_COMBATANT, sort_combatants};
use crate::models::{Combat, Combatant};
use crate::world_events::{EVENT_CODE_COMBAT_CHANGED, record_world_event_pg};

/// A combat's combatants, unordered.
pub(crate) async fn combatants_of_pg(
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

/// [`super::load_combat`] through sqlx (spec 109).
pub(crate) async fn load_combat_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    combat: Combat,
    user_id: Uuid,
    is_admin: bool,
) -> Result<GraphQLCombat, String> {
    let mut combatants = combatants_of_pg(&mut *conn, combat.id)
        .await
        .map_err(|e| format!("Failed to load combatants: {e}"))?;

    sort_combatants(&mut combatants);
    let mut budgets = crate::combat::budget::budgets_for_pg(
        &mut *conn,
        systems_dir,
        combat.world_id,
        &combatants,
    )
    .await
    .map_err(|e| format!("Failed to load budgets: {e}"))?;

    let runs_the_world = crate::auth::world_membership::actor_in_world_pg(
        &mut *conn,
        user_id,
        is_admin,
        combat.world_id,
    )
    .await
    .runs_the_world();
    if !runs_the_world {
        let token_ids: Vec<Uuid> = combatants.iter().filter_map(|c| c.token_id).collect();
        let readable =
            crate::auth::npc_visibility::readable_token_names_sync_pg(&mut *conn, &token_ids)
                .await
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

/// The world's running combat, if any. `ended_at IS NULL` is the same
/// predicate as the partial unique index, so this can only ever match one.
pub(crate) async fn find_active_combat_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> Result<Option<Combat>, String> {
    sqlx::query_as!(
        Combat,
        "SELECT id, world_id, scene_id, round, active_combatant_id, ended_at, created_by,
                created_at, updated_at, auto_apply
         FROM world_combats WHERE world_id = $1 AND ended_at IS NULL LIMIT 1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| format!("Failed to load combat: {e}"))
}

/// [`super::combat_world`] through sqlx (spec 109).
pub(crate) async fn combat_world_pg(
    conn: &mut PgConnection,
    combat_id: Uuid,
) -> Result<Combat, String> {
    sqlx::query_as!(
        Combat,
        "SELECT id, world_id, scene_id, round, active_combatant_id, ended_at, created_by,
                created_at, updated_at, auto_apply
         FROM world_combats WHERE id = $1",
        combat_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| "Combat not found".to_string())
}

/// [`super::touch_and_broadcast`] through sqlx (spec 109).
pub(crate) async fn touch_and_broadcast_pg(
    conn: &mut PgConnection,
    combat_id: Uuid,
    world_id: Uuid,
    user_id: Uuid,
) -> Result<(), String> {
    sqlx::query!(
        "UPDATE world_combats SET updated_at = $2 WHERE id = $1",
        combat_id,
        chrono::Utc::now().naive_utc(),
    )
    .execute(&mut *conn)
    .await
    .map_err(|e| format!("Failed to touch combat: {e}"))?;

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
