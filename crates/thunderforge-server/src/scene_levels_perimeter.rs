//! Spec 088 FR-092: a level's new background brings its edge walls, and
//! takes the old background's with it. Run inside the level's transaction.

use sqlx::PgConnection;
use uuid::Uuid;

use crate::map_import::perimeter::{
    is_marked, lies_on_bounds, perimeter_metadata, perimeter_walls,
};
use crate::map_import::{ScenePlacement, WallInsert};
use crate::world_events::{EVENT_CODE_WALL_CHANGED, record_world_event_pg};

/// An uploaded image's size in pixels.
async fn image_size(conn: &mut PgConnection, asset_id: Uuid) -> Result<(f64, f64), sqlx::Error> {
    let row = sqlx::query!(
        "SELECT width_px, height_px FROM canvas_image_assets WHERE asset_id = $1 LIMIT 1",
        asset_id
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok((f64::from(row.width_px), f64::from(row.height_px)))
}

/// Spec 109: a sqlx twin of `map_import::stale_perimeter` (area E), run on
/// this transaction's connection. The level's walls that are marked as edge
/// walls and still lie on one of `bounds`.
async fn stale_perimeter(
    conn: &mut PgConnection,
    scene_id: Uuid,
    level_id: Uuid,
    bounds: &[(f64, f64)],
) -> Result<Vec<Uuid>, sqlx::Error> {
    let marked = sqlx::query!(
        "SELECT wall_id, x1, y1, x2, y2, metadata FROM walls
         WHERE scene_id = $1 AND level_id = $2 AND metadata IS NOT NULL",
        scene_id,
        level_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(marked
        .into_iter()
        .filter(|row| {
            let wall = WallInsert {
                x1: row.x1,
                y1: row.y1,
                x2: row.x2,
                y2: row.y2,
                blocks_vision: true,
                blocks_movement: true,
                door_state: "none",
                perimeter: true,
            };
            is_marked(row.metadata.as_ref())
                && bounds
                    .iter()
                    .any(|&(width, height)| lies_on_bounds(&wall, width, height))
        })
        .map(|row| row.wall_id)
        .collect())
}

/// The level's board was `old_size` (and `old_asset`'s image, if it had
/// one); it is now `new_asset`'s image. Delete the edge walls still on the
/// old bounds, wall the new image's edges where the level's other walls
/// leave them open, and tell every client about each wall.
pub(super) async fn replace_level_perimeter(
    conn: &mut PgConnection,
    user_id: Uuid,
    scene_id: Uuid,
    level_id: Uuid,
    old_size: (i32, i32),
    old_asset: Option<Uuid>,
    new_asset: Uuid,
) -> Result<(), sqlx::Error> {
    let mut old_bounds = vec![(f64::from(old_size.0), f64::from(old_size.1))];
    if let Some(asset) = old_asset {
        old_bounds.push(image_size(conn, asset).await?);
    }
    let (width, height) = image_size(conn, new_asset).await?;
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_one(&mut *conn)
    .await?;

    let stale = stale_perimeter(conn, scene_id, level_id, &old_bounds).await?;
    if !stale.is_empty() {
        sqlx::query!("DELETE FROM walls WHERE wall_id = ANY($1)", &stale)
            .execute(&mut *conn)
            .await?;
        for wall_id in stale {
            announce(conn, world_id, scene_id, user_id, "deleted", wall_id).await;
        }
    }

    let others: Vec<WallInsert> = sqlx::query!(
        "SELECT x1, y1, x2, y2 FROM walls WHERE level_id = $1",
        level_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| WallInsert {
        x1: row.x1,
        y1: row.y1,
        x2: row.x2,
        y2: row.y2,
        blocks_vision: true,
        blocks_movement: true,
        door_state: "none",
        perimeter: false,
    })
    .collect();
    let placement = ScenePlacement {
        // Only the rectangle matters to the edges.
        grid_size: 0.0,
        width,
        height,
    };
    let now = chrono::Utc::now().naive_utc();
    for wall in perimeter_walls(&placement, &others) {
        let wall_id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO walls
                 (wall_id, scene_id, level_id, x1, y1, x2, y2, blocks_vision,
                  blocks_movement, door_state, metadata, created_by, updated_by,
                  created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12, $13, $13)",
            wall_id,
            scene_id,
            level_id,
            wall.x1,
            wall.y1,
            wall.x2,
            wall.y2,
            wall.blocks_vision,
            wall.blocks_movement,
            wall.door_state,
            perimeter_metadata(),
            user_id,
            now,
        )
        .execute(&mut *conn)
        .await?;
        announce(conn, world_id, scene_id, user_id, "created", wall_id).await;
    }
    Ok(())
}

async fn announce(
    conn: &mut PgConnection,
    world_id: Uuid,
    scene_id: Uuid,
    user_id: Uuid,
    action: &str,
    wall_id: Uuid,
) {
    let _ = record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_WALL_CHANGED,
        Some(serde_json::json!({
            "action": action,
            "wall_id": wall_id,
            "scene_id": scene_id,
        })),
        user_id,
    )
    .await;
}
