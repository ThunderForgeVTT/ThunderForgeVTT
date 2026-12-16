//! How many squares a creature fills (spec 046 FR-030, research R10).
//!
//! A pack declares its sizes in `combat.sizes`: where a creature's size is
//! kept (`source`) and how many squares a side each size fills. This resolves
//! a token to that number, for the board (`tokenGrid`) and for measuring an
//! attack (`combat::reach`), so the square an ogre is drawn over and the
//! square its reach is measured from are one answer.
//!
//! - A **linked** token is its actor, so its size is its actor's.
//! - An unlinked **copy** is its NPC in every respect but hit points
//!   (ADR-102), so its size is its NPC's too — unless the pack keeps size
//!   among a creature's resources, which is the one slot a copy holds itself.
//! - A token with **no actor**, a system with **no sizes** (M1), a sheet with
//!   **no size**, or a size the system does not declare: one square.

use std::collections::HashMap;

use uuid::Uuid;

use crate::combat::manifest::{combat_for_system, slot_key};
// The tests declare sizes by hand (`use super::*`).
#[cfg(test)]
use thunderforge_pack_system_spec::combat::SystemSizes;

/// What a size means — one square by default, and the footprint a declared
/// size names — is the shared rules' (`thunderforge_combat::size`, ADR-113).
/// This module finds which record a token's size is read from.
pub use thunderforge_combat::size::{DEFAULT_FOOTPRINT, footprint_from};

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

struct TokenRowPg {
    token_id: Uuid,
    actor_id: Option<Uuid>,
    linked: bool,
    system_data: Option<serde_json::Value>,
}

/// The footprint of every token in a scene, one query for the tokens and one
/// for their actors' sheets however many there are.
pub async fn footprints_in_scene_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
) -> Result<HashMap<Uuid, f32>, sqlx::Error> {
    let rows = sqlx::query_as!(
        TokenRowPg,
        "SELECT token_id, actor_id, linked, system_data FROM tokens WHERE scene_id = $1",
        scene_id
    )
    .fetch_all(&mut *conn)
    .await?;
    resolve_rows_pg(conn, systems_dir, scene_id, rows).await
}

/// The footprint of the named tokens, all on one scene.
pub async fn footprints_of_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    token_ids: &[Uuid],
) -> Result<HashMap<Uuid, f32>, sqlx::Error> {
    let rows = sqlx::query_as!(
        TokenRowPg,
        "SELECT token_id, actor_id, linked, system_data FROM tokens
         WHERE scene_id = $1 AND token_id = ANY($2)",
        scene_id,
        token_ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    resolve_rows_pg(conn, systems_dir, scene_id, rows).await
}

async fn resolve_rows_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    rows: Vec<TokenRowPg>,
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
    let sheets = sqlx::query_as!(
        crate::models::ActorSystemData,
        "SELECT id, actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                trait_data, spell_data, created_by, updated_by, created_at, updated_at
         FROM world_actor_system_data WHERE actor_id = ANY($1)",
        &actor_ids
    )
    .fetch_all(&mut *conn)
    .await?;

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
            // The sheet in this system, else whichever the actor has.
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use thunderforge_pack_system_spec::combat::{SystemFieldRef, SystemSizeCategory};

    fn sizes() -> SystemSizes {
        SystemSizes {
            source: SystemFieldRef {
                slot: "traitData".into(),
                field: "size".into(),
            },
            categories: vec![
                SystemSizeCategory {
                    id: "tiny".into(),
                    label: "Tiny".into(),
                    footprint: 0.5,
                },
                SystemSizeCategory {
                    id: "large".into(),
                    label: "Large".into(),
                    footprint: 2.0,
                },
            ],
        }
    }

    #[test]
    fn a_declared_size_is_its_footprint() {
        assert_eq!(
            footprint_from(&sizes(), Some(&json!({ "size": "large" }))),
            2.0
        );
        assert_eq!(
            footprint_from(&sizes(), Some(&json!({ "size": "tiny" }))),
            0.5
        );
    }

    #[test]
    fn anything_else_fills_one_square() {
        for slot in [
            None,
            Some(json!({})),
            Some(json!({ "size": "colossal" })),
            Some(json!({ "size": 2 })),
            Some(json!({ "other": "large" })),
        ] {
            assert_eq!(
                footprint_from(&sizes(), slot.as_ref()),
                DEFAULT_FOOTPRINT,
                "{slot:?}"
            );
        }
    }
}
