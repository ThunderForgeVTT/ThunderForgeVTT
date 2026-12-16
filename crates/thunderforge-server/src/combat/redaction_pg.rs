//! Spec 109: a viewer's sight of a scene through sqlx, beside the Diesel
//! loader in the parent module until that goes (T035). The same reads in the
//! same order.

use std::collections::{HashMap, HashSet};

use sqlx::PgConnection;
use thunderforge_canvas_core::Vec2;
use thunderforge_canvas_core::lighting::LightSource;
use thunderforge_canvas_core::wall::WallSet;
use uuid::Uuid;

use super::{Party, Placed, SceneSight, ambient_from, resolved};
use crate::declared_values::ActorSlots;
use crate::vision_profiles::{cells_to_world, resolve, vision_declaration_for_system};
use thunderforge_canvas_core::vision::VisionProfile;

impl SceneSight {
    /// [`SceneSight::for_viewer`] through sqlx.
    pub async fn for_viewer_pg(
        conn: &mut PgConnection,
        systems_dir: &str,
        user_id: Uuid,
        is_admin: bool,
        scene_id: Uuid,
    ) -> Result<SceneSight, sqlx::Error> {
        let scene = sqlx::query!(
            "SELECT world_id, grid_size, ambient_light FROM scenes WHERE scene_id = $1 LIMIT 1",
            scene_id
        )
        .fetch_one(&mut *conn)
        .await?;
        let (world_id, grid_size) = (scene.world_id, scene.grid_size);

        let runs_the_world =
            crate::auth::world_membership::actor_in_world_pg(conn, user_id, is_admin, world_id)
                .await
                .runs_the_world();
        let mut sight = SceneSight {
            runs_the_world,
            controlled: HashSet::new(),
            placed: HashMap::new(),
            eyes: Vec::new(),
            lights: Vec::new(),
            walls: WallSet::default(),
            ambient: ambient_from(&scene.ambient_light),
        };
        if runs_the_world {
            return Ok(sight);
        }

        sight.controlled =
            crate::combat::controllers::controlled_tokens_in_scene_pg(conn, user_id, scene_id)
                .await?
                .into_iter()
                .collect();

        let rows = sqlx::query!(
            r#"SELECT t.token_id, t.x, t.y, t.actor_id, t.name_visible_to_players,
                      a.is_npc AS "is_npc?", a.visible_to_players AS "visible_to_players?"
               FROM tokens t LEFT JOIN world_actors a ON a.id = t.actor_id
               WHERE t.scene_id = $1"#,
            scene_id
        )
        .fetch_all(&mut *conn)
        .await?;
        for row in &rows {
            // One switch (owner decision 2026-09-15): a hidden NPC's token is
            // an unknown party in the log however its own switch stands.
            let actor = row
                .is_npc
                .zip(row.visible_to_players)
                .map(|(is_npc, visible)| crate::auth::npc_visibility::SeenActor {
                    is_npc,
                    visible_to_players: visible,
                });
            sight.placed.insert(
                row.token_id,
                Placed {
                    at: Vec2::new(row.x as f32, row.y as f32),
                    name_visible: crate::auth::npc_visibility::player_may_read_token_name(
                        row.name_visible_to_players,
                        actor,
                    ),
                },
            );
        }
        // A viewer with no token here sees nobody: nothing else is needed.
        if sight.controlled.is_empty() {
            return Ok(sight);
        }

        let wall_rows = sqlx::query_as!(
            crate::models::Wall,
            "SELECT wall_id, scene_id, x1, y1, x2, y2, blocks_vision, blocks_movement,
                    door_state, metadata, created_by, updated_by, created_at, updated_at,
                    locked, secret, level_id
             FROM walls WHERE scene_id = $1",
            scene_id
        )
        .fetch_all(&mut *conn)
        .await?;
        sight.walls = crate::movement::wall_set_from_rows(&wall_rows);

        // The system's sight: every eye's darkvision and every carried light,
        // from each creature's own sheet, as `tokenVision` resolves them.
        let system_id = sqlx::query_scalar!(
            "SELECT game_system_id FROM worlds WHERE id = $1 LIMIT 1",
            world_id
        )
        .fetch_one(&mut *conn)
        .await?;
        let declaration = system_id
            .as_deref()
            .map(|id| vision_declaration_for_system(systems_dir, id))
            .unwrap_or_default();
        let declared = declaration != Default::default();
        let slots: HashMap<Uuid, ActorSlots> = if declared {
            let actor_ids: Vec<Uuid> = rows.iter().filter_map(|row| row.actor_id).collect();
            sqlx::query!(
                "SELECT actor_id, ability_data, resource_data, proficiency_data, trait_data
                 FROM world_actor_system_data WHERE actor_id = ANY($1)",
                &actor_ids
            )
            .fetch_all(&mut *conn)
            .await?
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
            .collect()
        } else {
            HashMap::new()
        };

        for row in &rows {
            let token_id = &row.token_id;
            let at = Vec2::new(row.x as f32, row.y as f32);
            let seen_by = row
                .actor_id
                .and_then(|id| slots.get(&id))
                .map(|slot| resolve(slot, &declaration));
            if let Some(vision) = &seen_by {
                let bright = cells_to_world(vision.carried_bright, grid_size);
                let dim = cells_to_world(vision.carried_dim, grid_size);
                if let Some(light) = LightSource::carried(&token_id.to_string(), bright, dim) {
                    sight.lights.push(resolved(&light, at));
                }
            }
            if sight.controlled.contains(token_id) {
                let darkvision = seen_by
                    .map(|vision| cells_to_world(vision.darkvision, grid_size))
                    .unwrap_or(0.0);
                sight
                    .eyes
                    .push((at, VisionProfile::with_darkvision(darkvision)));
            }
        }

        let light_rows = sqlx::query!(
            "SELECT light_id, x, y, radius, bright_radius, intensity, color, attached_token_id,
                    casts_shadows
             FROM light_sources WHERE scene_id = $1",
            scene_id
        )
        .fetch_all(&mut *conn)
        .await?;
        for light_row in light_rows {
            let at = match light_row.attached_token_id {
                // An attached light is where its token is, and a light
                // attached to a token that is not here lights nothing.
                Some(token) => match sight.placed.get(&token) {
                    Some(placed) => placed.at,
                    None => continue,
                },
                None => Vec2::new(light_row.x as f32, light_row.y as f32),
            };
            let light = LightSource {
                id: light_row.light_id.to_string(),
                x: light_row.x as f32,
                y: light_row.y as f32,
                radius: light_row.radius as f32,
                intensity: light_row.intensity as f32,
                color: light_row.color,
                attached_token_id: light_row.attached_token_id.map(|t| t.to_string()),
                casts_shadows: light_row.casts_shadows,
                // The stored bright reach, as every board draws it (FR-061).
                bright_radius: Some(light_row.bright_radius as f32),
                // A flicker is drawn only; sight reads the light as steady.
                flicker: 0.0,
            };
            sight.lights.push(resolved(&light, at));
        }

        Ok(sight)
    }
}

/// [`SceneSight::party`] for a single token, loading the scene for it.
pub async fn party_for_viewer_pg(
    conn: &mut PgConnection,
    systems_dir: &str,
    viewer: Uuid,
    is_admin: bool,
    token_id: Option<Uuid>,
    label: &str,
    scene_id: Uuid,
) -> Result<Party, sqlx::Error> {
    let sight = SceneSight::for_viewer_pg(conn, systems_dir, viewer, is_admin, scene_id).await?;
    Ok(sight.party(token_id, label))
}
