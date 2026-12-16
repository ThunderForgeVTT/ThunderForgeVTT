//! Spec 088 FR-092: a level given a new background is walled at the image's
//! edges, and given another, the walls move with it.

use super::tests::{Table, seat_a_table};
use super::*;
use crate::map_import::WallInsert;
use crate::map_import::perimeter::{is_marked, lies_on_bounds};
use crate::test_support::db_sync;

/// An image uploaded to the table's world, `w` x `h` pixels.
fn image(t: &Table, w: i32, h: i32) -> Uuid {
    let (world_id, scene_id, gm) = (t.world_id, t.scene_id, t.gm);
    let asset_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO canvas_image_assets
                     (asset_id, world_id, scene_id, owner_user_id, storage_path,
                      original_format, width_px, height_px, byte_size, kind, created_by,
                      updated_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, 'webp', $6, $7, 1, $8, $4, $4, $9, $9)",
                asset_id,
                world_id,
                Some(scene_id),
                gm,
                format!("test/{asset_id}.webp"),
                w,
                h,
                crate::db_types::CanvasImageAssetKindEnum::Background
                    as crate::db_types::CanvasImageAssetKindEnum,
                now,
            )
            .execute(c)
            .await
        })
    })
    .expect("an image is uploaded");
    asset_id
}

fn change(t: &Table, level_id: Uuid, changes: LevelChanges) {
    let gm = t.gm;
    db_sync(move |c| {
        Box::pin(async move {
            update_level(c, gm, false, level_id, changes)
                .await
                .map(|_| ())
                .map_err(|e| format!("{e:?}"))
        })
    })
    .expect("the GM changes the level");
}

fn background(asset: Uuid) -> LevelChanges {
    LevelChanges {
        background_asset_id: Some(asset),
        wall_edges: true,
        ..LevelChanges::default()
    }
}

/// The level's walls, with their marks.
fn walls_on(_t: &Table, level_id: Uuid) -> Vec<WallInsert> {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "SELECT x1, y1, x2, y2, metadata FROM walls WHERE level_id = $1",
                level_id
            )
            .fetch_all(c)
            .await
        })
    })
    .unwrap()
    .into_iter()
    .map(|row| WallInsert {
        x1: row.x1,
        y1: row.y1,
        x2: row.x2,
        y2: row.y2,
        blocks_vision: true,
        blocks_movement: true,
        door_state: "none",
        perimeter: is_marked(row.metadata.as_ref()),
    })
    .collect()
}

fn all_on(walls: &[WallInsert], w: f64, h: f64) -> bool {
    walls
        .iter()
        .all(|wall| wall.perimeter && lies_on_bounds(wall, w, h))
}

#[test]
fn a_new_background_is_walled_at_the_images_edges() {
    let t = seat_a_table();
    change(&t, t.ground, background(image(&t, 800, 600)));
    let walls = walls_on(&t, t.ground);
    assert_eq!(walls.len(), 4);
    assert!(all_on(&walls, 800.0, 600.0));
}

#[test]
fn a_second_background_moves_the_edge_walls() {
    let t = seat_a_table();
    change(&t, t.ground, background(image(&t, 800, 600)));
    change(&t, t.ground, background(image(&t, 1000, 400)));
    let walls = walls_on(&t, t.ground);
    assert_eq!(walls.len(), 4, "the old set is replaced, not kept");
    assert!(all_on(&walls, 1000.0, 400.0));
}

#[test]
fn unticked_a_new_background_adds_no_walls() {
    let t = seat_a_table();
    change(
        &t,
        t.ground,
        LevelChanges {
            wall_edges: false,
            ..background(image(&t, 800, 600))
        },
    );
    assert!(walls_on(&t, t.ground).is_empty());
}

#[test]
fn clearing_the_background_or_renaming_leaves_the_walls() {
    let t = seat_a_table();
    change(&t, t.ground, background(image(&t, 800, 600)));
    change(
        &t,
        t.ground,
        LevelChanges {
            name: Some("Cellar".to_string()),
            wall_edges: true,
            ..LevelChanges::default()
        },
    );
    change(
        &t,
        t.ground,
        LevelChanges {
            clear_background: true,
            wall_edges: true,
            ..LevelChanges::default()
        },
    );
    let walls = walls_on(&t, t.ground);
    assert_eq!(walls.len(), 4);
    assert!(all_on(&walls, 800.0, 600.0));
}

#[test]
fn an_upper_floors_edges_are_its_own_and_are_announced() {
    let t = seat_a_table();
    let loft = t.level("Loft");
    change(&t, loft, background(image(&t, 640, 640)));
    assert_eq!(walls_on(&t, loft).len(), 4);
    assert!(
        walls_on(&t, t.ground).is_empty(),
        "the ground floor is untouched"
    );

    let world_id = t.world_id;
    let created = db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT token_event FROM world_events WHERE world_id = $1 AND event_code = $2",
                world_id,
                crate::world_events::EVENT_CODE_WALL_CHANGED,
            )
            .fetch_all(c)
            .await
        })
    })
    .unwrap()
    .into_iter()
    .flatten()
    .filter(|payload| payload["action"] == "created")
    .count();
    assert_eq!(created, 4, "every client hears of each wall");
}
