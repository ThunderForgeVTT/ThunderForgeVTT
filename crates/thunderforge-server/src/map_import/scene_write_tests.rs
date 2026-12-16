use super::tests::read_fixture;
use super::*;

/// Hotfix (vtt-dev, 2026-10-09): an import rewrites the scene's art and size
/// and must say so in `updated_at`. It did not — the row kept its creation
/// time, so it read as never having changed after a map was put on it.
#[tokio::test]
async fn an_import_bumps_the_scenes_updated_at() {
    use crate::test_support::pg::*;
    use crate::test_support::test_app_state;

    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut db = test_db();
    let owner_id = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, owner_id);
    let scene_id = insert_test_scene(&mut db, world_id, owner_id);
    let long_ago = chrono::NaiveDate::from_ymd_opt(2020, 1, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    sqlx::query!(
        "UPDATE scenes SET updated_at = $2 WHERE scene_id = $1",
        scene_id,
        long_ago
    )
    .execute(&state.pg)
    .await
    .expect("age the scene");

    import_uvtt_impl(
        &state,
        owner_id,
        false,
        scene_id,
        read_fixture("little-fish-academy.dd2vtt"),
        false,
    )
    .await
    .expect("little-fish-academy should import");

    let updated_at: chrono::NaiveDateTime = sqlx::query_scalar!(
        "SELECT updated_at FROM scenes WHERE scene_id = $1",
        scene_id
    )
    .fetch_one(&state.pg)
    .await
    .expect("scene should reload");
    assert!(
        updated_at > long_ago,
        "an import must bump the scene's updated_at, still {updated_at}"
    );
}
