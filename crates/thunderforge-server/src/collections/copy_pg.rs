//! Spec 109 (T019): the sqlx path of a collection copy, beside the Diesel
//! one in the parent module until that goes (T035).

use super::*;

/// [`rescue_actors_sync`] through sqlx (spec 109): the same copies in the
/// same order, on the rescue's connection.
pub(crate) async fn rescue_actors(
    conn: &mut sqlx::PgConnection,
    destination_world_id: Uuid,
    player: Uuid,
    actor_ids: &[Uuid],
) -> Result<CopyContext, CopyError> {
    let mut ctx = CopyContext {
        destination_world_id,
        user_id: player,
        ability_map: HashMap::new(),
        item_map: HashMap::new(),
        actor_map: HashMap::new(),
        lore_map: HashMap::new(),
        scene_map: HashMap::new(),
        created: Vec::new(),
        notes: Vec::new(),
    };

    let abilities = sqlx::query_scalar!(
        r#"SELECT DISTINCT ability_id AS "ability_id!" FROM world_actor_abilities
           WHERE actor_id = ANY($1) AND ability_id IS NOT NULL"#,
        actor_ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    for ability in abilities {
        copy_ability_pg(&mut *conn, &mut ctx, ability).await?;
    }

    let items = sqlx::query_scalar!(
        r#"SELECT DISTINCT item_id AS "item_id!" FROM world_actor_inventory
           WHERE actor_id = ANY($1) AND item_id IS NOT NULL"#,
        actor_ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    for item in items {
        copy_item_pg(&mut *conn, &mut ctx, item).await?;
    }

    for actor in actor_ids {
        copy_actor_pg(&mut *conn, &mut ctx, *actor).await?;
    }
    crate::combat::attack_fields::carry_copied_attack_fields_pg(
        &mut *conn,
        &ctx.ability_map,
        &ctx.item_map,
    )
    .await?;
    Ok(ctx)
}

/// [`copy_ability`] through sqlx (spec 109).
async fn copy_ability_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_id: Uuid,
) -> Result<(), CopyError> {
    use crate::compendium::origin::ContentOrigin;

    let source = sqlx::query!(
        "SELECT name, description, classification, grade, gm_only
         FROM world_abilities WHERE id = $1",
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    // Only authored content can be in a collection (spec 049 FR-054a), and
    // `gm_only` is preserved rather than reset — fail closed, as in
    // `copy_ability`.
    let copy = sqlx::query!(
        "INSERT INTO world_abilities (origin, world_id, name, description, classification,
             grade, gm_only, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)
         RETURNING id, name",
        ContentOrigin::Authored as ContentOrigin,
        ctx.destination_world_id,
        source.name,
        source.description,
        source.classification,
        source.grade,
        source.gm_only,
        ctx.user_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    let effects = sqlx::query!(
        "SELECT effect_type, formula, target, trigger_kind, sort_order
         FROM world_ability_effects WHERE ability_id = $1 ORDER BY sort_order ASC",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    for effect in effects {
        if effect.formula.trim().is_empty()
            || !effect.formula.chars().any(|c| c.is_ascii_alphanumeric())
        {
            return Err(CopyError(format!(
                "Source ability has an invalid effect formula: {:?}",
                effect.formula
            )));
        }
        sqlx::query!(
            "INSERT INTO world_ability_effects (ability_id, effect_type, formula, target,
                 trigger_kind, sort_order)
             VALUES ($1, $2, $3, $4, $5, $6)",
            copy.id,
            effect.effect_type,
            effect.formula,
            effect.target,
            effect.trigger_kind,
            effect.sort_order,
        )
        .execute(&mut *conn)
        .await?;
    }

    ctx.ability_map.insert(source_id, copy.id);
    ctx.record("ability", copy.id, &copy.name);
    Ok(())
}

/// [`copy_item`] through sqlx (spec 109).
async fn copy_item_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_id: Uuid,
) -> Result<(), CopyError> {
    use crate::compendium::origin::ContentOrigin;

    let source = sqlx::query!(
        "SELECT name, description, icon_asset_id FROM world_items WHERE id = $1",
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    let new_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    // FR-018: the icon travels, as in `copy_item`.
    sqlx::query!(
        "INSERT INTO world_items (origin, id, world_id, name, description, icon_asset_id,
             created_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)",
        ContentOrigin::Authored as ContentOrigin,
        new_id,
        ctx.destination_world_id,
        source.name,
        source.description,
        source.icon_asset_id,
        ctx.user_id,
        now,
    )
    .execute(&mut *conn)
    .await?;

    let effects = sqlx::query!(
        "SELECT effect_type, formula, target, trigger_kind, sort_order
         FROM world_item_effects WHERE item_id = $1 ORDER BY sort_order ASC",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    for effect in effects {
        sqlx::query!(
            "INSERT INTO world_item_effects (id, item_id, effect_type, formula, target,
                 trigger_kind, sort_order, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)",
            Uuid::now_v7(),
            new_id,
            effect.effect_type,
            effect.formula,
            effect.target,
            effect.trigger_kind,
            effect.sort_order,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }

    ctx.item_map.insert(source_id, new_id);
    ctx.record("item", new_id, &source.name);
    Ok(())
}

/// [`copy_actor`] through sqlx (spec 109): the same landing scene, the same
/// rows and the same declared losses.
async fn copy_actor_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_id: Uuid,
) -> Result<(), CopyError> {
    use crate::compendium::origin::ContentOrigin;

    let source = sqlx::query!(
        "SELECT label, description, actor_type, game_system_id, is_npc, scene_id,
                visible_to_players, is_unique
         FROM world_actors WHERE id = $1",
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    let label = source.label;

    // FR-015a, as in `copy_actor`: its own scene if that came along, else the
    // destination's active scene, else its oldest, else refused.
    let destination_scene = match ctx.scene_map.get(&source.scene_id) {
        Some(copied) => *copied,
        None => {
            let active: Option<Uuid> = sqlx::query_scalar!(
                "SELECT active_scene_id FROM worlds WHERE id = $1",
                ctx.destination_world_id,
            )
            .fetch_optional(&mut *conn)
            .await?
            .flatten();

            let landing = match active {
                Some(scene_id) => Some(scene_id),
                None => {
                    sqlx::query_scalar!(
                        "SELECT scene_id FROM scenes WHERE world_id = $1
                     ORDER BY created_at ASC LIMIT 1",
                        ctx.destination_world_id,
                    )
                    .fetch_optional(&mut *conn)
                    .await?
                }
            };

            match landing {
                Some(scene_id) => {
                    ctx.notes.push(format!(
                        "\"{label}\" was placed in this world's current scene, because the scene it came from was not in this collection."
                    ));
                    scene_id
                }
                None => {
                    return Err(CopyError(format!(
                        "\"{label}\" needs a scene to live in, and the destination world has none. \
                         Create a scene there first, or include one in the collection."
                    )));
                }
            }
        }
    };

    let new_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type, game_system_id,
             label, description, created_by, owned_by, is_public, is_npc, visible_to_players,
             is_unique, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, false, $10, $11, $12, $13, $13)",
        ContentOrigin::Authored as ContentOrigin,
        new_id,
        ctx.destination_world_id,
        destination_scene,
        source.actor_type,
        source.game_system_id,
        label,
        source.description,
        ctx.user_id,
        source.is_npc,
        source.visible_to_players,
        source.is_unique,
        now,
    )
    .execute(&mut *conn)
    .await?;

    // FR-018 and spec 044 FR-039: the imagery and its hero specs travel.
    let images = sqlx::query!(
        "SELECT role, asset_id, hero_spec FROM world_actor_images WHERE actor_id = $1",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    for image in images {
        sqlx::query!(
            "INSERT INTO world_actor_images (id, actor_id, role, asset_id, hero_spec,
                 created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $6, $7, $7)",
            Uuid::now_v7(),
            new_id,
            image.role,
            image.asset_id,
            image.hero_spec,
            ctx.user_id,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }

    // FR-014: an actor that knows an included ability must know the copy.
    let known = sqlx::query!(
        "SELECT ability_id, ability_name_snapshot FROM world_actor_abilities WHERE actor_id = $1",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    for row in known {
        let mapped = row
            .ability_id
            .and_then(|id| ctx.ability_map.get(&id).copied());
        if row.ability_id.is_some() && mapped.is_none() {
            ctx.note_missing_reference(&label, &row.ability_name_snapshot);
        }
        sqlx::query!(
            "INSERT INTO world_actor_abilities (id, actor_id, ability_id, ability_name_snapshot,
                 created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $5)",
            Uuid::now_v7(),
            new_id,
            mapped,
            row.ability_name_snapshot,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }

    let inventory = sqlx::query!(
        "SELECT item_id, item_name_snapshot, quantity FROM world_actor_inventory
         WHERE actor_id = $1",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    for row in inventory {
        let mapped = row.item_id.and_then(|id| ctx.item_map.get(&id).copied());
        if row.item_id.is_some() && mapped.is_none() {
            ctx.note_missing_reference(&label, &row.item_name_snapshot);
        }
        sqlx::query!(
            "INSERT INTO world_actor_inventory (id, actor_id, item_id, item_name_snapshot,
                 quantity, created_at, updated_at, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $6, $7, $7)",
            Uuid::now_v7(),
            new_id,
            mapped,
            row.item_name_snapshot,
            row.quantity,
            now,
            ctx.user_id,
        )
        .execute(&mut *conn)
        .await?;
    }

    ctx.actor_map.insert(source_id, new_id);
    ctx.record("actor", new_id, &label);
    Ok(())
}
