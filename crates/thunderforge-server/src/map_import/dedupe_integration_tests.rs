use super::*;

/// The same map imported twice stores its bytes once.
///
/// Measured before this existed: 4,387 asset rows holding 61 distinct
/// images — 2,695 MB of storage for 116 MB of content, because importing a
/// map into a second world wrote the whole thing again.
///
/// Two *different* worlds deliberately. Restricting reuse to one world
/// would have reclaimed 3.8 MB of that 2,579 MB: the duplication is almost
/// entirely across worlds, which is exactly what a shared map looks like.
#[tokio::test]
#[ignore = "requires a reachable RustFS and Postgres"]
async fn the_same_map_imported_into_two_worlds_is_stored_once() {
    use crate::test_support::pg::*;

    crate::test_support::load_dotenv();
    let state = crate::test_support::test_app_state();
    let mut conn = test_db();

    let owner_a = insert_test_user(&mut conn);
    let world_a = insert_test_world(&mut conn, owner_a);
    let scene_a = insert_test_scene(&mut conn, world_a, owner_a);

    let owner_b = insert_test_user(&mut conn);
    let world_b = insert_test_world(&mut conn, owner_b);
    let scene_b = insert_test_scene(&mut conn, world_b, owner_b);

    let raw = super::tests::read_fixture("chamber-of-echoing-grief.dd2vtt");
    import_uvtt_impl(&state, owner_a, false, scene_a, raw.clone(), false)
        .await
        .expect("first import should succeed");
    import_uvtt_impl(&state, owner_b, false, scene_b, raw, false)
        .await
        .expect("second import should succeed");

    let paths: Vec<(uuid::Uuid, String)> = sqlx::query!(
        "SELECT world_id, storage_path FROM canvas_image_assets WHERE world_id = ANY($1)",
        &[world_a, world_b][..]
    )
    .fetch_all(&state.pg)
    .await
    .expect("both assets should load")
    .into_iter()
    .map(|row| (row.world_id, row.storage_path))
    .collect();

    assert_eq!(paths.len(), 2, "each world still gets its own asset row");
    assert_eq!(
        paths[0].1, paths[1].1,
        "and both rows name one stored object"
    );
    assert_ne!(
        paths[0].0, paths[1].0,
        "while belonging to different worlds — which is what keeps the \
         permission check per-world"
    );
}
