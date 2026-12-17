//! Spec 111: the reads, the scene background and the removals. The tickets
//! themselves are `image_upload_tickets_tests`.

use super::*;
use crate::graphql::mutations_assets::upload_canvas_image_impl;
use crate::graphql::mutations_lore_images::upload_lore_image_impl;
use crate::test_support::pg::{
    insert_test_lore_entry, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::{test_app_state, tiny_png_bytes};

async fn lore_image(state: &AppState, owner: Uuid, entry: Uuid) -> Uuid {
    upload_lore_image_impl(
        state,
        owner,
        false,
        entry,
        None,
        "image/png".into(),
        tiny_png_bytes(),
    )
    .await
    .expect("the owner uploads")
    .id
}

async fn scene_image(state: &AppState, owner: Uuid, world: Uuid, scene: Uuid) -> Uuid {
    upload_canvas_image_impl(
        state,
        owner,
        world,
        scene,
        GraphQLCanvasImageAssetKind::Background,
        tiny_png_bytes(),
    )
    .await
    .expect("the owner uploads")
    .asset_id
}

#[tokio::test]
async fn a_lore_image_is_listed_and_removed_unless_the_text_shows_it() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let entry = insert_test_lore_entry(&mut db, world, gm);
    let shown = lore_image(&state, gm, entry).await;
    let cover = lore_image(&state, gm, entry).await;

    let listed = lore_entry_images_impl(&state, Viewer::caller(gm, false), entry)
        .await
        .unwrap();
    let ids: Vec<Uuid> = listed.iter().map(|i| i.id).collect();
    assert_eq!(ids, vec![cover, shown], "newest first");

    sqlx::query!(
        "UPDATE world_lore_entries SET content = $2, cover_asset_id = $3 WHERE id = $1",
        entry,
        format!("A sign: ![sign](/lore-assets/{shown})"),
        cover,
    )
    .execute(&state.pg)
    .await
    .unwrap();

    let refused = remove_lore_image_impl(&state, gm, false, shown).await;
    assert!(refused.is_err_and(|e| e.message.contains("still shows")));

    assert!(
        remove_lore_image_impl(&state, gm, false, cover)
            .await
            .unwrap()
    );
    let cover_now = sqlx::query_scalar!(
        "SELECT cover_asset_id FROM world_lore_entries WHERE id = $1",
        entry
    )
    .fetch_one(&state.pg)
    .await
    .unwrap();
    assert_eq!(cover_now, None, "the cover went with it");
}

#[tokio::test]
async fn a_player_may_neither_remove_a_lore_image_nor_set_a_background() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let entry = insert_test_lore_entry(&mut db, world, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let image = lore_image(&state, gm, entry).await;
    let art = scene_image(&state, gm, world, scene).await;
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, player, "Player");

    assert!(
        remove_lore_image_impl(&state, player, false, image)
            .await
            .is_err()
    );
    assert!(
        set_scene_background_impl(&state, player, false, scene, art, true)
            .await
            .is_err()
    );
    assert!(
        clear_scene_background_impl(&state, player, false, scene)
            .await
            .is_err()
    );
    // Its Game Master reads the scene's images.
    let images = scene_images_impl(&state, gm, false, scene).await.unwrap();
    assert!(images.iter().any(|i| i.id == art));
}

#[tokio::test]
async fn a_background_is_set_and_cleared_but_not_on_the_scene_in_play() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let art = scene_image(&state, gm, world, scene).await;

    let set = set_scene_background_impl(&state, gm, false, scene, art, true)
        .await
        .expect("set");
    assert!(set.background);
    assert!(
        clear_scene_background_impl(&state, gm, false, scene)
            .await
            .unwrap()
    );
    assert!(
        !clear_scene_background_impl(&state, gm, false, scene)
            .await
            .unwrap(),
        "nothing left to clear"
    );

    // The scene on the table, while the world is played: the table's.
    sqlx::query!(
        "UPDATE worlds SET active_scene_id = $2 WHERE id = $1",
        world,
        scene
    )
    .execute(&state.pg)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO world_live_play (world_id, last_beat_at) VALUES ($1, now())
         ON CONFLICT (world_id) DO UPDATE SET last_beat_at = now()",
        world
    )
    .execute(&state.pg)
    .await
    .unwrap();
    let refused = set_scene_background_impl(&state, gm, false, scene, art, true).await;
    assert!(refused.is_err_and(|e| e.message.contains("in play")));
    let refused = clear_scene_background_impl(&state, gm, false, scene).await;
    assert!(refused.is_err_and(|e| e.message.contains("in play")));
}

#[tokio::test]
async fn another_worlds_image_is_not_a_background() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let elsewhere = insert_test_world(&mut db, gm);
    let other_scene = insert_test_scene(&mut db, elsewhere, gm);
    let foreign = scene_image(&state, gm, elsewhere, other_scene).await;

    let refused = set_scene_background_impl(&state, gm, false, scene, foreign, true).await;
    assert!(refused.is_err_and(|e| e.message.contains("not in this world")));
}

#[tokio::test]
async fn an_outsider_reads_no_images() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let entry = insert_test_lore_entry(&mut db, world, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let outsider = insert_test_user(&mut db);

    assert!(
        lore_entry_images_impl(&state, Viewer::caller(outsider, false), entry)
            .await
            .is_err()
    );
    assert!(
        world_images_for(&state, outsider, false, world)
            .await
            .is_err()
    );
    assert!(
        scene_images_impl(&state, outsider, false, scene)
            .await
            .is_err()
    );
}
