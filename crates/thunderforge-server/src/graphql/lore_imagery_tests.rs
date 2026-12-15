//! Spec 108 US1 (T005): setting an entry's cover, lead image and drop cap.

use super::*;
use crate::test_support::{
    insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_app_state,
};

fn asset(conn: &mut PgConnection, entry: Uuid, by: Uuid) -> Uuid {
    let id = Uuid::now_v7();
    diesel::insert_into(world_lore_image_assets::table)
        .values((
            world_lore_image_assets::id.eq(id),
            world_lore_image_assets::lore_entry_id.eq(entry),
            world_lore_image_assets::uploaded_by.eq(by),
            world_lore_image_assets::content_type.eq("image/webp"),
            world_lore_image_assets::byte_size.eq(10_i64),
            world_lore_image_assets::created_at.eq(Utc::now().naive_utc()),
        ))
        .execute(conn)
        .expect("asset");
    id
}

fn input(entry: Uuid) -> LoreEntryImageryInput {
    LoreEntryImageryInput {
        lore_entry_id: entry,
        cover_asset_id: MaybeUndefined::Undefined,
        cover_focal_x: None,
        cover_focal_y: None,
        lead_asset_id: MaybeUndefined::Undefined,
        lead_caption: MaybeUndefined::Undefined,
        drop_cap: None,
    }
}

use diesel::PgConnection;

#[tokio::test]
async fn an_editor_sets_replaces_and_clears_the_look_of_an_entry() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let gm = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    let entry = insert_test_lore_entry(&mut conn, world, gm);
    let first = asset(&mut conn, entry, gm);
    let second = asset(&mut conn, entry, gm);
    drop(conn);

    let set = set_lore_entry_imagery_impl(
        &state,
        gm,
        false,
        LoreEntryImageryInput {
            cover_asset_id: MaybeUndefined::Value(first),
            cover_focal_x: Some(0.8),
            cover_focal_y: Some(0.25),
            lead_asset_id: MaybeUndefined::Value(second),
            lead_caption: MaybeUndefined::Value("  Mother Hesk, drawn by Pell ".into()),
            drop_cap: Some(true),
            ..input(entry)
        },
    )
    .await
    .expect("set");
    assert_eq!(set.cover_asset_id, Some(first));
    assert!((set.cover_focal_x - 0.8).abs() < 1e-6);
    assert!((set.cover_focal_y - 0.25).abs() < 1e-6);
    assert_eq!(set.lead_asset_id, Some(second));
    assert_eq!(
        set.lead_caption.as_deref(),
        Some("Mother Hesk, drawn by Pell")
    );
    assert!(set.drop_cap);

    // Leaving fields out changes nothing; null takes an image off.
    let replaced = set_lore_entry_imagery_impl(
        &state,
        gm,
        false,
        LoreEntryImageryInput {
            cover_asset_id: MaybeUndefined::Value(second),
            lead_asset_id: MaybeUndefined::Null,
            ..input(entry)
        },
    )
    .await
    .expect("replace");
    assert_eq!(replaced.cover_asset_id, Some(second));
    assert!(
        (replaced.cover_focal_x - 0.8).abs() < 1e-6,
        "focal point kept"
    );
    assert_eq!(replaced.lead_asset_id, None);
    assert_eq!(
        replaced.lead_caption.as_deref(),
        Some("Mother Hesk, drawn by Pell")
    );
    assert!(replaced.drop_cap);
}

#[tokio::test]
async fn an_image_from_another_entry_or_a_bad_focal_point_is_refused() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let gm = insert_test_user(&mut conn);
    let player = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    insert_test_world_member(&mut conn, world, player, "Player");
    let entry = insert_test_lore_entry(&mut conn, world, gm);
    let other = insert_test_lore_entry(&mut conn, world, gm);
    let elsewhere = asset(&mut conn, other, gm);
    let own = asset(&mut conn, entry, gm);
    drop(conn);

    let refused = set_lore_entry_imagery_impl(
        &state,
        gm,
        false,
        LoreEntryImageryInput {
            cover_asset_id: MaybeUndefined::Value(elsewhere),
            ..input(entry)
        },
    )
    .await;
    assert!(
        matches!(refused, Err(ImageryError::OtherEntry)),
        "{refused:?}"
    );

    let bad = set_lore_entry_imagery_impl(
        &state,
        gm,
        false,
        LoreEntryImageryInput {
            cover_focal_x: Some(1.5),
            ..input(entry)
        },
    )
    .await;
    assert!(matches!(bad, Err(ImageryError::BadFocalPoint)), "{bad:?}");

    let long = set_lore_entry_imagery_impl(
        &state,
        gm,
        false,
        LoreEntryImageryInput {
            lead_caption: MaybeUndefined::Value("x".repeat(MAX_CAPTION_CHARS + 1)),
            ..input(entry)
        },
    )
    .await;
    assert!(
        matches!(long, Err(ImageryError::CaptionTooLong)),
        "{long:?}"
    );

    // A player who may only read the entry cannot change its look.
    let viewer = set_lore_entry_imagery_impl(
        &state,
        player,
        false,
        LoreEntryImageryInput {
            cover_asset_id: MaybeUndefined::Value(own),
            ..input(entry)
        },
    )
    .await;
    assert!(viewer.is_err());
}
