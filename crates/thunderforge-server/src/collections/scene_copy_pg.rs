//! Copying a scene: the rows, in order, with their declared losses. The
//! module documentation of `scene_copy` says what a scene is and why.

use std::collections::HashMap;

use uuid::Uuid;

use super::super::copy::{CopyContext, CopyError};
use crate::db_types::CanvasImageAssetKindEnum;

/// Copies the scene `source_id` into the destination world, on the copy's
/// transaction.
pub async fn copy_scene_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_id: Uuid,
) -> Result<(), CopyError> {
    let source = sqlx::query!(
        r#"SELECT name, description, type AS "type_", grid_size, grid_type, width, height,
                  metadata, background_image_path, background_asset_id, summary_markdown,
                  summary_rendered_html
           FROM scenes WHERE scene_id = $1 LIMIT 1"#,
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    // `UNIQUE (world_id, name)`: copying twice into one world, or into the
    // world it came from, must produce two scenes rather than a conflict.
    let name = unique_scene_name(&mut *conn, ctx.destination_world_id, &source.name).await?;

    let new_scene_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();

    // The background asset is named in a second pass below: the asset row's
    // `scene_id` points back here, so the scene has to exist first. Arrives
    // hidden, the default for a new scene: a recipient decides when their
    // players see it.
    sqlx::query!(
        "INSERT INTO scenes (scene_id, world_id, name, description, type, grid_size, grid_type,
             width, height, metadata, owner_id, created_at, updated_at, background_image_path,
             background_asset_id, summary_markdown, summary_rendered_html, hidden,
             preview_asset_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12, $13, NULL, $14, $15,
             true, NULL)",
        new_scene_id,
        ctx.destination_world_id,
        name,
        source.description,
        source.type_,
        source.grid_size,
        source.grid_type,
        source.width,
        source.height,
        source.metadata,
        ctx.user_id,
        now,
        source.background_image_path,
        source.summary_markdown,
        source.summary_rendered_html,
    )
    .execute(&mut *conn)
    .await?;

    // The background asset, now that there is a scene for it to belong to.
    if let Some(asset_id) = source.background_asset_id {
        let new_asset_id = copy_background_asset(&mut *conn, ctx, asset_id, new_scene_id).await?;
        if new_asset_id.is_some() {
            sqlx::query!(
                "UPDATE scenes SET background_asset_id = $1 WHERE scene_id = $2",
                new_asset_id,
                new_scene_id,
            )
            .execute(&mut *conn)
            .await?;
        }
    }

    // --- levels ---
    let (level_map, entry_level) = copy_levels(&mut *conn, ctx, source_id, new_scene_id).await?;
    let level_of = |old: Uuid| level_map.get(&old).copied().unwrap_or(entry_level);

    // --- walls (SC-008a) ---
    let wall_rows = sqlx::query!(
        "SELECT level_id, x1, y1, x2, y2, blocks_vision, blocks_movement, metadata, door_state,
                locked, secret
         FROM walls WHERE scene_id = $1",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    for wall in wall_rows {
        sqlx::query!(
            "INSERT INTO walls (wall_id, scene_id, level_id, x1, y1, x2, y2, blocks_vision,
                 blocks_movement, metadata, created_by, updated_by, created_at, updated_at,
                 door_state, locked, secret)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11, $12, $12, $13, $14, $15)",
            Uuid::now_v7(),
            new_scene_id,
            level_of(wall.level_id),
            wall.x1,
            wall.y1,
            wall.x2,
            wall.y2,
            wall.blocks_vision,
            wall.blocks_movement,
            wall.metadata,
            ctx.user_id,
            now,
            wall.door_state,
            wall.locked,
            wall.secret,
        )
        .execute(&mut *conn)
        .await?;
    }

    // --- lighting (SC-008a) ---
    let light_rows = sqlx::query!(
        "SELECT level_id, x, y, radius, bright_radius, intensity, color, casts_shadows, metadata
         FROM light_sources WHERE scene_id = $1",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    for light in light_rows {
        // A light attached to a token loses that attachment, because tokens
        // are not copied. It stays where it was standing.
        sqlx::query!(
            "INSERT INTO light_sources (light_id, scene_id, level_id, x, y, radius, bright_radius,
                 intensity, color, attached_token_id, casts_shadows, metadata, created_by,
                 updated_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NULL, $10, $11, $12, $12, $13, $13)",
            Uuid::now_v7(),
            new_scene_id,
            level_of(light.level_id),
            light.x,
            light.y,
            light.radius,
            light.bright_radius,
            light.intensity,
            light.color,
            light.casts_shadows,
            light.metadata,
            ctx.user_id,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }

    // --- drawn scenery ---
    let shape_rows = sqlx::query!(
        "SELECT level_id, kind, geometry, text, style, visible_to_players, metadata
         FROM shapes WHERE scene_id = $1",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    for shape in shape_rows {
        sqlx::query!(
            "INSERT INTO shapes (shape_id, scene_id, level_id, kind, geometry, text, style,
                 visible_to_players, metadata, created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10, $11, $11)",
            Uuid::now_v7(),
            new_scene_id,
            level_of(shape.level_id),
            shape.kind,
            shape.geometry,
            shape.text,
            shape.style,
            shape.visible_to_players,
            shape.metadata,
            ctx.user_id,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }

    // --- what stayed behind, declared (FR-015) ---
    let token_count = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM tokens WHERE scene_id = $1"#,
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    if token_count > 0 {
        ctx.notes.push(format!(
            "\"{name}\" had {token_count} token{} placed on it. Tokens are part of a game in progress rather than the place itself, so they were not copied.",
            if token_count == 1 { "" } else { "s" }
        ));
    }

    let fog_count = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM fog_masks WHERE scene_id = $1"#,
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    if fog_count > 0 {
        ctx.notes.push(format!(
            "\"{name}\" carried explored-area fog from its own game, which was not copied."
        ));
    }

    let interactive_count = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM interactives WHERE scene_id = $1"#,
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    if interactive_count > 0 {
        ctx.notes.push(format!(
            "\"{name}\" had {interactive_count} interactive element{} wired to its own world's content, which {} not copied.",
            if interactive_count == 1 { "" } else { "s" },
            if interactive_count == 1 { "was" } else { "were" }
        ));
    }

    ctx.scene_map.insert(source_id, new_scene_id);
    ctx.record("scene", new_scene_id, &name);
    Ok(())
}

/// The source scene's levels, rebuilt under the new scene: the source's entry
/// level renamed onto the one the database made with the scene, the others
/// new rows. Returns each source level's copy and the new entry level.
async fn copy_levels(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_id: Uuid,
    new_scene_id: Uuid,
) -> Result<(HashMap<Uuid, Uuid>, Uuid), CopyError> {
    let source_levels = sqlx::query!(
        "SELECT level_id, name, sort_order, is_entry, hidden, background_image_path,
                background_asset_id, width, height, ambient_light
         FROM scene_levels WHERE scene_id = $1 ORDER BY sort_order ASC",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    let new_entry = sqlx::query_scalar!(
        "SELECT level_id FROM scene_levels WHERE scene_id = $1 AND is_entry = true LIMIT 1",
        new_scene_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    let now = chrono::Utc::now().naive_utc();
    let mut map = HashMap::new();
    for level in source_levels {
        if level.is_entry {
            sqlx::query!(
                "UPDATE scene_levels SET name = $1, sort_order = $2, hidden = $3
                 WHERE level_id = $4",
                level.name,
                level.sort_order,
                level.hidden,
                new_entry,
            )
            .execute(&mut *conn)
            .await?;
            map.insert(level.level_id, new_entry);
            continue;
        }

        let new_level_id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO scene_levels (level_id, scene_id, name, sort_order, is_entry, hidden,
                 background_image_path, width, height, ambient_light, created_by, updated_by,
                 created_at, updated_at)
             VALUES ($1, $2, $3, $4, false, $5, $6, $7, $8, $9, $10, $10, $11, $11)",
            new_level_id,
            new_scene_id,
            level.name,
            level.sort_order,
            level.hidden,
            level.background_image_path,
            level.width,
            level.height,
            level.ambient_light,
            ctx.user_id,
            now,
        )
        .execute(&mut *conn)
        .await?;
        // Each floor's image, on the same terms as the scene's own.
        if let Some(asset_id) = level.background_asset_id {
            let copied = copy_background_asset(&mut *conn, ctx, asset_id, new_scene_id).await?;
            sqlx::query!(
                "UPDATE scene_levels SET background_asset_id = $1 WHERE level_id = $2",
                copied,
                new_level_id,
            )
            .execute(&mut *conn)
            .await?;
        }
        map.insert(level.level_id, new_level_id);
    }
    Ok((map, new_entry))
}

/// A new asset row in the destination world on the **same** `storage_path`,
/// or `None` when the source asset row has gone.
async fn copy_background_asset(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_asset_id: Uuid,
    new_scene_id: Uuid,
) -> Result<Option<Uuid>, CopyError> {
    let source = sqlx::query!(
        r#"SELECT storage_path, original_format, width_px, height_px, byte_size,
                  kind AS "kind: CanvasImageAssetKindEnum", content_hash
           FROM canvas_image_assets WHERE asset_id = $1 LIMIT 1"#,
        source_asset_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(source) = source else {
        return Ok(None);
    };

    let new_asset_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    // The same object, not a copy of the bytes: SC-008 asserts that this adds
    // no new `storage_path`.
    sqlx::query!(
        "INSERT INTO canvas_image_assets (asset_id, world_id, scene_id, owner_user_id,
             storage_path, original_format, width_px, height_px, byte_size, kind, created_by,
             updated_by, created_at, updated_at, content_hash)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $4, $4, $11, $11, $12)",
        new_asset_id,
        ctx.destination_world_id,
        new_scene_id,
        ctx.user_id,
        source.storage_path,
        source.original_format,
        source.width_px,
        source.height_px,
        source.byte_size,
        source.kind as CanvasImageAssetKindEnum,
        now,
        source.content_hash,
    )
    .execute(&mut *conn)
    .await?;
    // Spec 112 FR-019: a generated background keeps its record. The target
    // is whatever scene the source record named; the copy names the new one.
    let source_scene = sqlx::query_scalar!(
        "SELECT target_id FROM image_generation_jobs
         WHERE state = 'accepted' AND asset_kind = 'canvas_image' AND asset_id = $1
         LIMIT 1",
        source_asset_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(source_scene) = source_scene {
        crate::image_generation::provenance::copy_records(
            &mut *conn,
            crate::image_generation::provenance::AssetKind::Canvas,
            source_scene,
            Some(source_asset_id),
            new_scene_id,
            Some(new_asset_id),
            ctx.destination_world_id,
            ctx.user_id,
        )
        .await?;
    }

    Ok(Some(new_asset_id))
}

/// A scene name free in this world, derived from the source's.
async fn unique_scene_name(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    desired: &str,
) -> Result<String, CopyError> {
    let mut candidate = desired.to_string();
    let mut suffix = 1;
    loop {
        let taken = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM scenes WHERE world_id = $1 AND name = $2"#,
            world_id,
            candidate,
        )
        .fetch_one(&mut *conn)
        .await?;
        if taken == 0 {
            return Ok(candidate);
        }
        suffix += 1;
        candidate = if suffix == 2 {
            format!("{desired} (copy)")
        } else {
            format!("{desired} (copy {})", suffix - 1)
        };
        if suffix > 1000 {
            return Err(CopyError(
                "Could not find a free name for a copied scene".to_string(),
            ));
        }
    }
}
