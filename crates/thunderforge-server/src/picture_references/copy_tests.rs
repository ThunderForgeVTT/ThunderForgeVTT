//! T057: which copies carry approved pictures (FR-033, research R8).

use uuid::Uuid;

use super::super::tests::{Room, notice_about, room};
use super::super::{ENTITY_TYPE, PLACE_KIND, store};
use crate::collections::copy::{CopyReceipt, copy_shared_collection_to_world_impl, rescue_actors};
use crate::graphql::mutations_actor_shares::{
    CopySharedActorInput, copy_shared_actor_to_world_impl, create_actor_share_link_impl,
};
use crate::graphql::mutations_collection_shares::create_collection_share_link_impl;
use crate::graphql::mutations_collection_shares::publishing_gate::publishable_instance;
use crate::graphql::mutations_collections::{
    AddCollectionMemberInput, CreateCollectionInput, add_collection_member_impl,
    create_collection_impl,
};
use crate::moderation::effective_status_pg;
use crate::publishing::an_agreement;
use crate::test_support::pg::{insert_test_scene, insert_test_user, insert_test_world, test_db};

/// A world of `who`'s with a scene for a copied character to stand in.
fn world_of(who: Uuid) -> Uuid {
    let mut db = test_db();
    let world = insert_test_world(&mut db, who);
    insert_test_scene(&mut db, world, who);
    world
}

/// The character and the location, copied through a collection's share code.
async fn by_collection(room: &Room, who: Uuid) -> (Uuid, Uuid, CopyReceipt) {
    let collection = create_collection_impl(
        &room.state,
        room.gm,
        false,
        CreateCollectionInput {
            world_id: room.world,
            name: "The keep".into(),
            description: None,
        },
    )
    .await
    .unwrap();
    for (member_type, member_id) in [("actor", room.actor), ("lore", room.entry)] {
        add_collection_member_impl(
            &room.state,
            room.gm,
            false,
            AddCollectionMemberInput {
                collection_id: collection.id,
                member_type: member_type.into(),
                member_id,
            },
        )
        .await
        .unwrap();
    }
    let agreement = an_agreement(&room.state).await;
    let share =
        create_collection_share_link_impl(&room.state, room.gm, false, collection.id, &agreement)
            .await
            .unwrap();
    let receipt = copy_shared_collection_to_world_impl(
        &room.state,
        who,
        false,
        share.share_code,
        world_of(who),
    )
    .await
    .unwrap();
    let of = |kind: &str| {
        let made = receipt.created.iter().find(|c| c.member_type == kind);
        made.expect("copied").id
    };
    (of("actor"), of("lore"), receipt)
}

/// The character, copied through its own share code.
async fn by_share(room: &Room, who: Uuid) -> Uuid {
    let agreement = an_agreement(&room.state).await;
    let share = create_actor_share_link_impl(&room.state, room.gm, false, room.actor, &agreement)
        .await
        .unwrap();
    copy_shared_actor_to_world_impl(
        &room.state,
        who,
        false,
        CopySharedActorInput {
            share_code: share.share_code,
            destination_world_id: world_of(who),
        },
    )
    .await
    .unwrap()
    .id
}

/// What a character's sheet says and the version it shows.
async fn sheet_of(room: &Room, actor: Uuid) -> Option<(String, Option<Uuid>)> {
    sqlx::query!(
        "SELECT subject, current_version_id FROM actor_reference_sheets WHERE actor_id = $1",
        actor
    )
    .fetch_optional(&room.state.pg)
    .await
    .unwrap()
    .map(|r| (r.subject, r.current_version_id))
}

/// A copy says the same of its character as the original does (spec 131).
async fn answered(room: &Room, actor: Uuid) {
    let row = sqlx::query!(
        "SELECT depicted_as, depicted_words FROM actor_reference_sheets WHERE actor_id = $1",
        actor
    )
    .fetch_one(&room.state.pg)
    .await
    .unwrap();
    assert_eq!(row.depicted_as.as_deref(), Some("something_else"));
    assert_eq!(row.depicted_words.as_deref(), Some("a construct"));
}

/// An entry's views in order: name and shown version.
async fn views_of(room: &Room, entry: Uuid) -> Vec<(String, Option<Uuid>)> {
    sqlx::query!(
        "SELECT name, current_version_id FROM lore_place_views
         WHERE lore_entry_id = $1 ORDER BY position",
        entry
    )
    .fetch_all(&room.state.pg)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.name, r.current_version_id))
    .collect()
}

#[tokio::test]
async fn a_rescued_character_keeps_its_sheet_when_the_original_goes() {
    let room = room();
    let sheet = room.sheet().await;
    let player = insert_test_user(&mut test_db());
    let home = world_of(player);

    let mut conn = room.state.pg.acquire().await.unwrap();
    // The player could not change the original: the rescue asks nobody.
    let ctx = rescue_actors(&mut conn, home, player, &[room.actor])
        .await
        .unwrap();
    drop(conn);
    let (subject, copied) = sheet_of(&room, ctx.actor_map[&room.actor]).await.unwrap();
    answered(&room, ctx.actor_map[&room.actor]).await;
    let copied = copied.unwrap();
    assert_eq!(subject, "a tall woman");
    assert_ne!(copied, sheet.id, "a version of its own");

    let key = room.key(copied).await;
    sqlx::query!("DELETE FROM worlds WHERE id = $1", room.world)
        .execute(&room.state.pg)
        .await
        .unwrap();
    store::sweep(&room.state).await.unwrap();
    assert!(room.stored(&key).await, "the copy still shows it");

    sqlx::query!("DELETE FROM worlds WHERE id = $1", home)
        .execute(&room.state.pg)
        .await
        .unwrap();
    store::sweep(&room.state).await.unwrap();
    assert!(!room.stored(&key).await, "the last to name it has gone");
}

#[tokio::test]
async fn a_copy_by_someone_who_could_change_the_original_carries() {
    let _publishing = publishable_instance();
    let room = room();
    room.set_kind(PLACE_KIND).await;
    room.sheet().await;
    room.view("the hearth").await;
    room.empty_view("the gate").await;

    let (actor, entry, _) = by_collection(&room, room.gm).await;
    let (subject, version) = sheet_of(&room, actor).await.unwrap();
    answered(&room, actor).await;
    assert_eq!(subject, "a tall woman");
    assert!(version.is_some());
    let views = views_of(&room, entry).await;
    let names: Vec<_> = views.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["the hearth", "the gate"]);
    assert!(views[0].1.is_some());
    assert!(views[1].1.is_none(), "still waits for its picture");
    let kind = sqlx::query_scalar!("SELECT kind FROM world_lore_entries WHERE id = $1", entry)
        .fetch_one(&room.state.pg)
        .await
        .unwrap();
    assert_eq!(kind.as_deref(), Some(PLACE_KIND), "views need a location");

    let shared = by_share(&room, room.gm).await;
    assert!(sheet_of(&room, shared).await.unwrap().1.is_some());
}

#[tokio::test]
async fn a_copy_by_anyone_else_carries_nothing_and_says_nothing() {
    let _publishing = publishable_instance();
    let room = room();
    room.set_kind(PLACE_KIND).await;
    let stranger = insert_test_user(&mut test_db());

    let (_, _, before) = by_collection(&room, stranger).await;
    room.sheet().await;
    room.view("the hearth").await;
    let (actor, entry, after) = by_collection(&room, stranger).await;
    assert_eq!(sheet_of(&room, actor).await, None);
    assert!(views_of(&room, entry).await.is_empty());
    assert_eq!(before.fidelity_notes, after.fidelity_notes);

    let member = room.member();
    assert_eq!(sheet_of(&room, by_share(&room, member).await).await, None);
}

#[tokio::test]
async fn a_takedown_reaches_the_copies_and_is_never_copied() {
    let _publishing = publishable_instance();
    let room = room();
    let sheet = room.sheet().await;
    let copy = by_share(&room, room.gm).await;
    let (_, copied) = sheet_of(&room, copy).await.unwrap();

    let copied = copied.unwrap();

    notice_about(&room.state, sheet.id).await;
    let mut conn = room.state.pg.acquire().await.unwrap();
    for version in [sheet.id, copied] {
        let status = effective_status_pg(&mut conn, ENTITY_TYPE, version)
            .await
            .unwrap();
        assert!(status.is_some(), "the original and its copy are both down");
    }
    drop(conn);
    let later = by_share(&room, room.gm).await;
    let (subject, version) = sheet_of(&room, later).await.unwrap();
    assert_eq!((subject.as_str(), version), ("a tall woman", None));
}
