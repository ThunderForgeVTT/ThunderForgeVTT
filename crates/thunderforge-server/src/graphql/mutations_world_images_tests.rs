//! Spec 105 T038/T040: setting, replacing and clearing a world's images,
//! and the link-preview switch.

use super::*;
use crate::test_support::pg::*;
use crate::test_support::test_app_state;

fn png(width: u32, height: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(width, height, image::Rgb([40, 90, 160]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encode png");
    bytes
}

async fn rows(state: &AppState, world_id: Uuid) -> Vec<WorldImage> {
    sqlx::query_as!(
        WorldImage,
        r#"SELECT id, world_id, role, uploaded_by, content_type, byte_size, width, height,
                  created_at AT TIME ZONE 'UTC' AS "created_at!"
           FROM world_images WHERE world_id = $1"#,
        world_id
    )
    .fetch_all(&state.pg)
    .await
    .expect("load")
}

#[tokio::test]
async fn the_game_master_sets_replaces_and_clears_an_image() {
    let state = test_app_state();
    let mut conn = test_db();
    let gm = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, gm);

    // An icon is kept within 512 px on its longest edge.
    let first = upload_world_image_impl(
        &state,
        gm,
        false,
        world_id,
        WorldImageRole::Icon,
        "image/png".into(),
        png(1000, 250),
    )
    .await
    .expect("upload");
    assert_eq!((first.width, first.height), (512, 128));

    let second = upload_world_image_impl(
        &state,
        gm,
        false,
        world_id,
        WorldImageRole::Icon,
        "image/png".into(),
        png(64, 64),
    )
    .await
    .expect("replace");
    let stored = rows(&state, world_id).await;
    assert_eq!(stored.len(), 1, "one icon, not two");
    assert_eq!(stored[0].id, second.id);
    assert_ne!(first.id, second.id);

    let images = world_images_of(&state, world_id).await.expect("images");
    assert_eq!(images.icon.map(|i| i.id), Some(second.id));
    assert!(images.header.is_none() && images.map.is_none());

    assert!(
        remove_world_image_impl(&state, gm, false, world_id, WorldImageRole::Icon)
            .await
            .expect("remove")
    );
    assert!(rows(&state, world_id).await.is_empty());
    assert!(
        !remove_world_image_impl(&state, gm, false, world_id, WorldImageRole::Icon)
            .await
            .expect("remove again")
    );
}

#[tokio::test]
async fn a_player_changes_nothing_about_the_look() {
    let state = test_app_state();
    let mut conn = test_db();
    let gm = insert_test_user(&mut conn);
    let player = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world_id, player, "Player");

    let refused = upload_world_image_impl(
        &state,
        player,
        false,
        world_id,
        WorldImageRole::Map,
        "image/png".into(),
        png(8, 8),
    )
    .await;
    assert!(refused.is_err());
    assert!(rows(&state, world_id).await.is_empty());
    assert!(
        remove_world_image_impl(&state, player, false, world_id, WorldImageRole::Map)
            .await
            .is_err()
    );
    assert!(
        set_world_link_previews_impl(&state, player, false, world_id, true)
            .await
            .is_err()
    );

    let world = set_world_link_previews_impl(&state, gm, false, world_id, true)
        .await
        .expect("gm sets previews");
    assert!(world.link_previews);
}

#[tokio::test]
async fn a_file_that_is_not_an_image_is_refused_in_plain_words() {
    let state = test_app_state();
    let mut conn = test_db();
    let gm = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, gm);

    let refused = upload_world_image_impl(
        &state,
        gm,
        false,
        world_id,
        WorldImageRole::Header,
        "text/plain".into(),
        b"not an image".to_vec(),
    )
    .await
    .expect_err("refused");
    assert!(refused.message.contains("could not be read as an image"));
    assert!(rows(&state, world_id).await.is_empty());
}
