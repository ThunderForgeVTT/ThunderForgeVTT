//! `addLairCombatant`: the Game Master puts a lair in the turn order (spec
//! 046 US6, FR-053, contracts/fight.md §1).
//!
//! Beside `mutations_combat.rs` (the tracker) so that file stays under the
//! length check. What a lair is, and how it acts, is `crate::combat::lair`.

use async_graphql::{Context, Error, Result as GraphQLResult};
use uuid::Uuid;

use crate::auth::world_membership::is_dm_of_world_on;
use crate::combat::lair::{LAIR_INITIATIVE, LAIR_TIEBREAK};
use crate::combat::records::KIND_LAIR;
use crate::graphql::mutations_combat::{
    GraphQLCombat, combat_world_pg, load_combat_pg, touch_and_broadcast_pg,
};
use crate::graphql::{app_state, authenticated_user};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

/// Add a lair to a running encounter: no token, no actor, at initiative
/// count 20, losing ties. Game Master only.
pub async fn add_lair_combatant_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    combat_id: Uuid,
    label: String,
) -> GraphQLResult<GraphQLCombat> {
    let label = label.trim().to_string();
    if label.is_empty() {
        return Err(Error::new("A lair needs a name"));
    }

    // The world is read from the combat row, never taken from the client.
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let combat = combat_world_pg(&mut conn, combat_id)
        .await
        .map_err(Error::new)?;
    let world_id = combat.world_id;
    if !is_dm_of_world_on(&mut conn, user_id, is_admin, world_id).await {
        return Err(Error::new("Only the GM may change combat"));
    }
    if combat.ended_at.is_some() {
        return Err(Error::new("This combat has already ended"));
    }

    refuse_if_paused_pg(&mut conn, world_id).await?;
    let systems_dir = &state.directories.systems_dir;

    async {
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_combatants
                 (id, combat_id, label, initiative, tiebreak, is_npc, kind, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, true, $6, $7, $7)",
            Uuid::now_v7(),
            combat_id,
            label,
            LAIR_INITIATIVE,
            LAIR_TIEBREAK,
            KIND_LAIR,
            now,
        )
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("Failed to add the lair: {e}"))?;
        // No budget row: a lair has none (`combat::budget`).
        touch_and_broadcast_pg(&mut conn, combat_id, world_id, user_id).await?;
        let combat = combat_world_pg(&mut conn, combat_id).await?;
        load_combat_pg(&mut conn, systems_dir, combat, user_id, is_admin).await
    }
    .await
    .map_err(Error::new)
}

#[derive(Default)]
pub struct CombatLairMutation;

#[async_graphql::Object]
impl CombatLairMutation {
    /// Put a lair in the turn order at initiative count 20, losing ties. Game
    /// Master only. A lair acts through `makeAttack` with `lairCombatantId`.
    async fn add_lair_combatant(
        &self,
        ctx: &Context<'_>,
        combat_id: Uuid,
        label: String,
    ) -> GraphQLResult<GraphQLCombat> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        add_lair_combatant_impl(state, user.user_id, user.is_admin, combat_id, label).await
    }
}
