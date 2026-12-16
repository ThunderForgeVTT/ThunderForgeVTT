//! `tokenVision(sceneId)` — how far each token in a scene can see.
//!
//! A sibling query keyed by token id, like `tokenAttributes`, rather than a
//! field on the token type. Same reason: the inputs are a system's manifest
//! and every actor's stored sheet, loaded once for a whole scene, and hanging
//! that off each token would turn one read into one per token.
//!
//! Spec 045 US6 and owner decision 2: the *system* says how its creatures see.
//! The server resolves it because the alternative is shipping each client the
//! manifest and every sheet and asking them all to agree.

use async_graphql::{Context, Error, Object, Result as GraphQLResult, SimpleObject};
use std::collections::HashMap;
use uuid::Uuid;

use crate::declared_values::ActorSlots;
use crate::graphql::{app_state, authenticated_user};
use crate::vision_profiles::{cells_to_world, resolve, units_of, vision_declaration_for_system};

/// One token's sight, in world units — what the engine's `set_token_vision`
/// takes, so no client has to know what a cell is worth.
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLTokenVision {
    pub token_id: Uuid,
    /// How far this token sees in darkness. Zero means ordinary sight.
    pub darkvision: f64,
    /// The bright reach of a light this character carries. Zero means none.
    pub carried_bright: f64,
    /// Its dim reach.
    pub carried_dim: f64,
}

/// What a distance on a scene is measured in: how much one grid square is
/// worth in its game system's units, what those units are called, and how many
/// world units wide a square is.
///
/// Spec 045 FR-061: a Game Master sets a light's reach as "20 ft", and the
/// board draws it in world units. The conversion is a system's (`vision.
/// unitsPerCell`/`unitLabel`) and a scene's (`gridSize`), both of which only
/// the server holds, so the Lights panel asks rather than guessing five feet.
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLSceneUnits {
    /// One grid square, in the system's units (5 for D&D 5e's feet).
    pub per_cell: f64,
    /// What the units are called ("ft").
    pub label: String,
    /// One grid square, in world units.
    pub grid_size: i32,
}

#[derive(Default)]
pub struct TokenVisionQuery;

#[Object]
impl TokenVisionQuery {
    /// The units a scene's distances are quoted in. A world with no system, or
    /// a system that declares none, measures in the default five-foot square.
    async fn scene_units(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
    ) -> GraphQLResult<GraphQLSceneUnits> {
        let user = authenticated_user(ctx)?;
        let user_id = user.user_id;
        let is_admin = user.is_admin;
        let state = app_state(ctx)?;
        let systems_dir = state.directories.systems_dir.clone();
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let scene = sqlx::query!(
            "SELECT s.world_id, s.grid_size, w.game_system_id
             FROM scenes s JOIN worlds w ON w.id = s.world_id
             WHERE s.scene_id = $1 LIMIT 1",
            scene_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| Error::new("Scene not found"))?;
        let (world_id, grid_size, system_id) =
            (scene.world_id, scene.grid_size, scene.game_system_id);

        let actor =
            crate::world::twins::actor_in_world(&mut conn, user_id, is_admin, world_id).await;
        if actor.role.is_none() && !actor.is_site_admin {
            return Err(Error::new("Not a member of this world"));
        }

        let units = system_id
            .as_deref()
            .map(|id| units_of(&vision_declaration_for_system(&systems_dir, id)))
            .unwrap_or_default();
        Ok(GraphQLSceneUnits {
            per_cell: f64::from(units.per_cell),
            label: units.label,
            grid_size,
        })
    }

    /// Vision for every token in a scene whose system declares any and whose
    /// character has some.
    ///
    /// A token that resolves to ordinary sight is **omitted**, not returned as
    /// zeroes. The list is "who sees unusually", and an entry saying "this
    /// creature sees nothing special" is the same claim as no entry, with more
    /// rows.
    async fn token_vision(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLTokenVision>> {
        let user = authenticated_user(ctx)?;
        let user_id = user.user_id;
        let is_admin = user.is_admin;
        let state = app_state(ctx)?;
        let systems_dir = state.directories.systems_dir.clone();

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        // Membership before anything is read, exactly as `tokenAttributes`
        // does: what a creature can see is world-scoped information about
        // somebody else's character.
        let scene = sqlx::query!(
            "SELECT world_id, grid_size FROM scenes WHERE scene_id = $1 LIMIT 1",
            scene_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| Error::new("Scene not found"))?;
        let (world_id, grid_size) = (scene.world_id, scene.grid_size);

        let actor =
            crate::world::twins::actor_in_world(&mut conn, user_id, is_admin, world_id).await;
        if actor.role.is_none() && !actor.is_site_admin {
            return Err(Error::new("Not a member of this world"));
        }

        let system_id: Option<String> = sqlx::query_scalar!(
            "SELECT game_system_id FROM worlds WHERE id = $1 LIMIT 1",
            world_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| Error::new(format!("Failed to read world: {e}")))?
        .flatten();

        let declaration = match system_id.as_deref() {
            Some(id) => vision_declaration_for_system(&systems_dir, id),
            // A world with no system declares no vision. Not an error.
            None => return Ok(Vec::new()),
        };
        // Nothing declared, nothing to resolve — and no reason to read a
        // single sheet.
        if declaration == Default::default() {
            return Ok(Vec::new());
        }

        let rows: Vec<(Uuid, Option<Uuid>)> = sqlx::query!(
            "SELECT token_id, actor_id FROM tokens WHERE scene_id = $1",
            scene_id
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| Error::new(format!("Failed to load tokens: {e}")))?
        .into_iter()
        .map(|row| (row.token_id, row.actor_id))
        .collect();

        let actor_ids: Vec<Uuid> = rows.iter().filter_map(|(_, a)| *a).collect();

        // One read for the whole scene, not one per token.
        let slots: HashMap<Uuid, ActorSlots> = sqlx::query!(
            "SELECT actor_id, ability_data, resource_data, proficiency_data, trait_data
             FROM world_actor_system_data WHERE actor_id = ANY($1)",
            &actor_ids
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            (
                row.actor_id,
                ActorSlots {
                    ability_data: row.ability_data,
                    resource_data: row.resource_data,
                    proficiency_data: row.proficiency_data,
                    trait_data: row.trait_data,
                },
            )
        })
        .collect();

        let mut out = Vec::new();
        for (token_id, actor_id) in rows {
            // A token bound to no actor is a marker, not a creature.
            let Some(slot) = actor_id.and_then(|id| slots.get(&id)) else {
                continue;
            };
            let resolved = resolve(slot, &declaration);
            if resolved.is_ordinary() {
                continue;
            }
            out.push(GraphQLTokenVision {
                token_id,
                darkvision: cells_to_world(resolved.darkvision, grid_size) as f64,
                carried_bright: cells_to_world(resolved.carried_bright, grid_size) as f64,
                carried_dim: cells_to_world(resolved.carried_dim, grid_size) as f64,
            });
        }

        Ok(out)
    }
}
