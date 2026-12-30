//! T058 and T059: a notice about an approved picture, a person's export, and
//! what goes with a deleted account.

use uuid::Uuid;

use super::super::PLACE_KIND;
use super::super::store;
use super::super::tests::{Room, notice_about, room};
use super::super::uses::Kind;
use super::made_from;
use crate::graphql::types::{ModerationActionType, ModerationEntityType};
use crate::users::{delete_user_data_owned, export_user_data_payload};

/// `job` ends with its picture kept as an actor image.
async fn kept(room: &Room, job: Uuid) -> Uuid {
    let asset = Uuid::now_v7();
    sqlx::query!(
        "UPDATE image_generation_jobs
         SET state = 'accepted', asset_kind = 'actor_image', asset_id = $2,
             finished_at = now(), accepted_at = now()
         WHERE id = $1",
        job,
        asset
    )
    .execute(&room.state.pg)
    .await
    .unwrap();
    asset
}

#[tokio::test]
async fn a_notice_disables_the_version_and_lists_what_was_made_from_it() {
    let room = room();
    let sheet = room.sheet().await;
    let asked = [(Kind::Sheet, room.actor)];
    let made = room.job(room.gm, &asked).await;
    let asset = kept(&room, made).await;
    let waiting = room.job(room.gm, &asked).await;

    let case = notice_about(&room.state, sheet.id).await;
    assert_eq!(case.entity_type, ModerationEntityType::PictureReference);
    assert_eq!(case.world_id, room.world);
    assert_eq!(case.current_status, ModerationActionType::ContentDisabled);

    let mut conn = room.state.pg.acquire().await.unwrap();
    let pictures = made_from(&mut conn, case.case_id).await.unwrap();
    drop(conn);
    assert_eq!(pictures.len(), 1, "a picture nobody kept is not listed");
    assert_eq!(pictures[0].asset_id, asset);
    assert_eq!(pictures[0].target_id, room.actor);
    assert_eq!(pictures[0].url, format!("/api/actor-assets/{asset}"));

    assert!(room.recheck(room.gm, waiting).await.is_err());
    assert!(
        room.check(
            crate::picture_references::Caller::person(room.gm, false),
            &asked
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn an_export_holds_the_persons_own_references_only() {
    let room = room();
    room.set_kind(PLACE_KIND).await;
    let sheet = room.sheet().await;
    room.view("the hearth").await;
    room.empty_view("the gate").await;

    let mine = export_user_data_payload(&room.state, room.gm)
        .await
        .unwrap();
    assert_eq!(mine.manifest.counts.reference_pictures, 2);
    let names: Vec<_> = mine.place_views.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["the hearth", "the gate"]);
    let exported = mine
        .reference_pictures
        .iter()
        .find(|p| p.id == sheet.id)
        .unwrap();
    assert_eq!(exported.actor_id, Some(room.actor));
    assert_eq!(exported.depicted_as.as_deref(), Some("something_else"));
    assert_eq!(exported.depicted_words.as_deref(), Some("a construct"));
    let json = serde_json::to_string(&mine.reference_pictures).unwrap();
    assert!(!json.contains("object_key") && !json.contains(store::PREFIX));

    let member = room.member();
    let theirs = export_user_data_payload(&room.state, member).await.unwrap();
    assert!(theirs.reference_pictures.is_empty() && theirs.place_views.is_empty());
}

#[tokio::test]
async fn an_account_takes_its_worlds_pictures_with_it() {
    let room = room();
    room.set_kind(PLACE_KIND).await;
    let sheet = room.sheet().await;
    let (_, view) = room.view("the hearth").await;
    let keys = [room.key(sheet.id).await, room.key(view.id).await];

    delete_user_data_owned(&room.state, room.gm).await.unwrap();
    store::sweep(&room.state).await.unwrap();
    for key in keys {
        assert!(!room.stored(&key).await, "nothing names it any more");
    }
}
