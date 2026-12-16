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

use diesel::PgConnection;
use diesel::prelude::*;
use uuid::Uuid;

use crate::combat::manifest::{combat_for_system, slot_key};
use crate::schema::{scenes, tokens, world_actor_system_data, world_actors, worlds};
// The tests declare sizes by hand (`use super::*`).
#[cfg(test)]
use thunderforge_pack_system_spec::combat::SystemSizes;

/// What a size means — one square by default, and the footprint a declared
/// size names — is the shared rules' (`thunderforge_combat::size`, ADR-113).
/// This module finds which record a token's size is read from.
pub use thunderforge_combat::size::{DEFAULT_FOOTPRINT, footprint_from};

type TokenRow = (Uuid, Option<Uuid>, bool, Option<serde_json::Value>);

/// The footprint of every token in a scene, one query for the tokens and one
/// for their actors' sheets however many there are.
pub fn footprints_in_scene(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
) -> QueryResult<HashMap<Uuid, f32>> {
    let rows: Vec<TokenRow> = tokens::table
        .filter(tokens::scene_id.eq(scene_id))
        .select((
            tokens::token_id,
            tokens::actor_id,
            tokens::linked,
            tokens::system_data,
        ))
        .load(conn)?;
    resolve_rows(conn, systems_dir, scene_id, rows)
}

/// The footprint of the named tokens, all on one scene.
pub fn footprints_of(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    token_ids: &[Uuid],
) -> QueryResult<HashMap<Uuid, f32>> {
    let rows: Vec<TokenRow> = tokens::table
        .filter(tokens::scene_id.eq(scene_id))
        .filter(tokens::token_id.eq_any(token_ids))
        .select((
            tokens::token_id,
            tokens::actor_id,
            tokens::linked,
            tokens::system_data,
        ))
        .load(conn)?;
    resolve_rows(conn, systems_dir, scene_id, rows)
}

fn resolve_rows(
    conn: &mut PgConnection,
    systems_dir: &str,
    scene_id: Uuid,
    rows: Vec<TokenRow>,
) -> QueryResult<HashMap<Uuid, f32>> {
    let mut out: HashMap<Uuid, f32> = rows
        .iter()
        .map(|(token_id, ..)| (*token_id, DEFAULT_FOOTPRINT))
        .collect();

    let world_system: Option<String> = scenes::table
        .inner_join(worlds::table.on(worlds::id.eq(scenes::world_id)))
        .filter(scenes::scene_id.eq(scene_id))
        .select(worlds::game_system_id)
        .first::<Option<String>>(conn)
        .optional()?
        .flatten();

    let actor_ids: Vec<Uuid> = rows.iter().filter_map(|row| row.1).collect();
    if actor_ids.is_empty() {
        return Ok(out);
    }
    let actor_systems: HashMap<Uuid, Option<String>> = world_actors::table
        .filter(world_actors::id.eq_any(&actor_ids))
        .select((world_actors::id, world_actors::game_system_id))
        .load::<(Uuid, Option<String>)>(conn)?
        .into_iter()
        .collect();
    let sheets: Vec<crate::models::ActorSystemData> = world_actor_system_data::table
        .filter(world_actor_system_data::actor_id.eq_any(&actor_ids))
        .select(crate::models::ActorSystemData::as_select())
        .load(conn)?;

    for (token_id, actor_id, linked, system_data) in rows {
        let Some(actor_id) = actor_id else {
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
        let footprint = if key == "resource_data" && !linked {
            footprint_from(sizes, system_data.as_ref())
        } else {
            // The sheet in this system, else whichever the actor has.
            let sheet = sheets
                .iter()
                .filter(|row| row.actor_id == actor_id)
                .max_by_key(|row| row.game_system_id == system_id);
            let slot = sheet.and_then(|row| crate::combat::hit_points::slot_column(row, &key));
            footprint_from(sizes, slot.as_ref())
        };
        out.insert(token_id, footprint);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Spec 109: the same reads through sqlx, beside the Diesel ones until those go
// (T035).
// ---------------------------------------------------------------------------

struct TokenRowPg {
    token_id: Uuid,
    actor_id: Option<Uuid>,
    linked: bool,
    system_data: Option<serde_json::Value>,
}

/// [`footprints_in_scene`] through sqlx (spec 109).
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

/// [`footprints_of`] through sqlx (spec 109).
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
