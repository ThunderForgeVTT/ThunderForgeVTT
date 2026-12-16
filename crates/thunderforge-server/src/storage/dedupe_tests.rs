use super::*;
use crate::test_support::pg::*;
use crate::test_support::test_app_state;
use sqlx::PgConnection;
use uuid::Uuid;

/// Insert an asset row directly, so these tests exercise the lookup rather
/// than the whole upload path.
async fn insert_asset(
    conn: &mut PgConnection,
    world_id: Uuid,
    owner: Uuid,
    storage_path: &str,
    content_hash: Option<&str>,
) -> Uuid {
    let asset_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO canvas_image_assets
             (asset_id, world_id, scene_id, owner_user_id, storage_path, original_format,
              width_px, height_px, byte_size, kind, created_by, updated_by, created_at,
              updated_at, content_hash)
         VALUES ($1, $2, NULL, $3, $4, 'png', 64, 64, 1024, $5, $3, $3, $6, $6, $7)",
        asset_id,
        world_id,
        owner,
        storage_path,
        crate::db_types::CanvasImageAssetKindEnum::Background
            as crate::db_types::CanvasImageAssetKindEnum,
        now,
        content_hash,
    )
    .execute(&mut *conn)
    .await
    .expect("asset row should insert");
    asset_id
}

fn unique_hash() -> String {
    // A real-shaped digest, unique per test run so a shared development
    // database cannot make one test's rows answer another's lookup.
    format!("{:064x}", Uuid::now_v7().as_u128())
}

#[tokio::test]
async fn bytes_already_stored_are_found_by_their_hash() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);

    let hash = unique_hash();
    insert_asset(
        &mut conn,
        world,
        owner,
        "worlds/a/original.webp",
        Some(&hash),
    )
    .await;

    assert_eq!(
        object_holding_pg(&mut conn, &hash).await.as_deref(),
        Some("worlds/a/original.webp")
    );
}

/// The case the whole feature is for, and the one a world-scoped lookup would
/// miss: 3,815 of the duplicated rows measured on 2026-09-03 share their bytes
/// with a row in a *different* world.
#[tokio::test]
async fn the_same_image_in_a_different_world_is_still_found() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner_a = insert_test_user(&mut db);
    let world_a = insert_test_world(&mut db, owner_a);
    let owner_b = insert_test_user(&mut db);
    let world_b = insert_test_world(&mut db, owner_b);

    let hash = unique_hash();
    insert_asset(
        &mut conn,
        world_a,
        owner_a,
        "worlds/a/map.webp",
        Some(&hash),
    )
    .await;

    // A different world, a different owner, the same bytes.
    let found = object_holding_pg(&mut conn, &hash).await;
    assert_eq!(found.as_deref(), Some("worlds/a/map.webp"));

    // And world B's own row can now name that object while remaining its own
    // row — which is what keeps the permission check per-world.
    let b_asset = insert_asset(&mut conn, world_b, owner_b, &found.unwrap(), Some(&hash)).await;
    let row = sqlx::query!(
        "SELECT world_id, storage_path FROM canvas_image_assets WHERE asset_id = $1",
        b_asset
    )
    .fetch_one(&mut *conn)
    .await
    .expect("world B's asset should load");
    let (b_world, b_path) = (row.world_id, row.storage_path);
    assert_eq!(
        b_world, world_b,
        "the row belongs to the world that made it"
    );
    assert_eq!(b_path, "worlds/a/map.webp", "and shares only the bytes");
}

#[tokio::test]
async fn different_bytes_are_never_confused_for_each_other() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);

    let stored = unique_hash();
    insert_asset(&mut conn, world, owner, "worlds/a/one.webp", Some(&stored)).await;

    assert_eq!(
        object_holding_pg(&mut conn, &unique_hash()).await,
        None,
        "a hash nothing holds must not resolve to somebody else's object"
    );
}

/// Rows written before the hash column existed answer nothing.
///
/// They are not *wrong* — `storage/backfill.rs` is filling them in behind live
/// traffic — but an un-hashed row cannot be shown to hold any particular
/// bytes, and reusing its object on a guess would serve one world another
/// world's image.
#[tokio::test]
async fn an_unhashed_row_is_never_reused() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);

    insert_asset(&mut conn, world, owner, "worlds/a/legacy.webp", None).await;

    // Not even for the empty string, which is what a careless NULL-to-text
    // conversion would produce.
    assert_eq!(object_holding_pg(&mut conn, "").await, None);
}

/// Deterministic, so repeated uploads of one image converge on one object
/// rather than scattering across whichever row the planner returned first.
#[tokio::test]
async fn the_oldest_copy_is_the_one_reused() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let hash = unique_hash();

    let first = insert_asset(&mut conn, world, owner, "worlds/a/first.webp", Some(&hash)).await;
    insert_asset(&mut conn, world, owner, "worlds/a/second.webp", Some(&hash)).await;

    // Ages made explicit rather than relying on insertion speed: two rows
    // written in the same millisecond would make this test flap.
    sqlx::query!(
        "UPDATE canvas_image_assets SET created_at = $2 WHERE asset_id = $1",
        first,
        chrono::Utc::now().naive_utc() - chrono::Duration::days(1),
    )
    .execute(&mut *conn)
    .await
    .expect("ageing the first row should succeed");

    assert_eq!(
        object_holding_pg(&mut conn, &hash).await.as_deref(),
        Some("worlds/a/first.webp")
    );
}
