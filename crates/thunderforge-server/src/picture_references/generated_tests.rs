//! Sheets and views made by a generator (spec 129): waiting until used, kept
//! from everyone who may not change what they show, and put in place by "Use
//! this".

use uuid::Uuid;

use super::tests::{Room, code, room};
use crate::auth::viewer::Viewer;
use crate::image_generation::accept::{self, Accepted};
use crate::image_generation::jobs::{self, JobRow};
use crate::image_generation::provenance::AssetKind;
use crate::image_generation::targets::{self, Target, TargetKind};
use crate::image_generation::{candidate, reports};
use crate::storage::rustfs::{self, RustFsConfig};
use crate::test_support::tiny_png_bytes;

impl Room {
    /// `who`'s finished picture for a sheet or a view, not used yet.
    async fn finished(&self, who: Uuid, kind: TargetKind, target: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        let key = format!("generated/{id}.png");
        let cfg = RustFsConfig::resolve(&self.state).await;
        rustfs::write_object(&cfg, &key, tiny_png_bytes(), "image/png")
            .await
            .expect("stored");
        let subject = (kind == TargetKind::ActorSheet).then_some("a tall woman");
        sqlx::query!(
            "INSERT INTO image_generation_jobs
               (id, world_id, target_kind, target_id, requested_by, requested_by_name,
                prompt, subject, shape, width, height, state, deadline_at, finished_at,
                candidate_key, candidate_content_type, candidate_expires_at)
             VALUES ($1, $2, $3, $4, $5, 'Someone', 'Grey cloak', $6, 'landscape', 768, 512,
                     'finished', now(), now(), $7, 'image/png', now() + interval '1 day')",
            id,
            self.world,
            kind.as_str(),
            target,
            who,
            subject,
            key
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
        id
    }

    async fn load(&self, job: Uuid) -> JobRow {
        let mut conn = self.state.pg.acquire().await.unwrap();
        jobs::load(&mut conn, job).await.unwrap().unwrap()
    }

    async fn accept(&self, who: Uuid, job: Uuid) -> async_graphql::Result<Accepted> {
        accept::accept(&self.state, who, false, None, job, false).await
    }

    async fn picture_for(&self, who: Uuid, job: Uuid) -> Option<String> {
        let job = self.load(job).await;
        reports::picture_url(&self.state, Viewer::caller(who, false), &job).await
    }
}

#[tokio::test]
async fn using_a_generated_sheet_makes_it_the_characters() {
    let room = room();
    let job = room
        .finished(room.gm, TargetKind::ActorSheet, room.actor)
        .await;
    let accepted = room.accept(room.gm, job).await.expect("used");
    assert!(accepted.attached);
    assert_eq!(accepted.asset_kind, AssetKind::Reference.as_str());
    assert_eq!(accepted.url, super::url(accepted.asset_id));
    let sheet = sqlx::query!(
        r#"SELECT s.subject, s.current_version_id, v.words
           FROM actor_reference_sheets s
           JOIN picture_reference_versions v ON v.id = s.current_version_id
           WHERE s.actor_id = $1"#,
        room.actor
    )
    .fetch_one(&room.state.pg)
    .await
    .unwrap();
    assert_eq!(sheet.subject, "a tall woman");
    assert_eq!(sheet.current_version_id, Some(accepted.asset_id));
    assert_eq!(sheet.words.as_deref(), Some("Grey cloak"));

    // The job names the picture it became.
    let row = room.load(job).await;
    assert_eq!(row.asset_id, Some(accepted.asset_id));
    assert_eq!(row.state, jobs::ACCEPTED);
}

#[tokio::test]
async fn using_a_generated_view_gives_it_its_picture() {
    let room = room();
    room.set_kind("location").await;
    let view = room.empty_view("The hall").await;
    let job = room.finished(room.gm, TargetKind::PlaceView, view).await;
    let accepted = room.accept(room.gm, job).await.expect("used");
    let current = sqlx::query_scalar!(
        "SELECT current_version_id FROM lore_place_views WHERE id = $1",
        view
    )
    .fetch_one(&room.state.pg)
    .await
    .unwrap();
    assert_eq!(current, Some(accepted.asset_id));
}

#[tokio::test]
async fn a_used_reference_is_shown_only_to_who_may_change_it() {
    let room = room();
    room.set_kind("location").await;
    let view = room.empty_view("The hall").await;
    for (kind, target) in [
        (TargetKind::ActorSheet, room.actor),
        (TargetKind::PlaceView, view),
    ] {
        let job = room.finished(room.gm, kind, target).await;
        let accepted = room.accept(room.gm, job).await.expect("used");
        assert_eq!(
            room.picture_for(room.gm, job).await,
            Some(super::url(accepted.asset_id))
        );
        assert_eq!(room.picture_for(room.member(), job).await, None);
    }
}

#[tokio::test]
async fn a_waiting_reference_is_read_under_the_rights_of_now() {
    let room = room();
    let player = room.member();
    room.grant_actor(player).await;
    let job = room
        .finished(player, TargetKind::ActorSheet, room.actor)
        .await;
    let row = room.load(job).await;
    assert!(candidate::read(&room.state, &row).await.is_ok());

    sqlx::query!(
        "DELETE FROM world_actor_permissions WHERE actor_id = $1 AND user_id = $2",
        room.actor,
        player
    )
    .execute(&room.state.pg)
    .await
    .unwrap();
    assert!(candidate::read(&room.state, &row).await.is_err());
    assert!(room.accept(player, job).await.is_err());
    let sheets = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM actor_reference_sheets WHERE actor_id = $1"#,
        room.actor
    )
    .fetch_one(&room.state.pg)
    .await
    .unwrap();
    assert_eq!(sheets, 0);
}

#[tokio::test]
async fn only_a_location_takes_a_view() {
    let room = room();
    room.set_kind("location").await;
    let view = room.empty_view("The hall").await;
    let target = Target::new(TargetKind::PlaceView, view, None).unwrap();
    let ask = |who: Uuid| targets::authorize(&room.state, who, false, &target, room.world);
    ask(room.gm).await.expect("a location");
    assert!(ask(room.member()).await.is_err());
    room.set_kind("item").await;
    let refused = ask(room.gm).await.unwrap_err();
    assert_eq!(code(&refused), "NOT_A_PLACE");
}
