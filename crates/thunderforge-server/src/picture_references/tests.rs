//! Spec 129's references: who may, the one refusal, limits, versions, and
//! which stored objects go. `test_app_state` has a pool of one connection,
//! so a function that asked for a second would hang here.

use uuid::Uuid;

use super::depicted::Depicted;
use super::store::{self, Owner, Version};
use super::uses::{self, Kind};
use super::*;
use crate::graphql::mutations_actor_claims::set_player_character_binding_impl;
use crate::graphql::mutations_actors::set_actor_art_locked_impl;
use crate::graphql::mutations_moderation::{
    SubmitTakedownNoticeInput, submit_takedown_notice_impl,
};
use crate::graphql::types::{GraphQLModerationCase, ModerationEntityType};
use crate::state::AppState;
use crate::storage::rustfs::{self, RustFsConfig};
use crate::test_support::pg::{
    insert_test_actor, insert_test_lore_entry, insert_test_scene, insert_test_user,
    insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::{test_app_state, tiny_png_bytes};

pub(super) struct Room {
    pub(super) state: AppState,
    pub(super) gm: Uuid,
    pub(super) world: Uuid,
    pub(super) scene: Uuid,
    pub(super) actor: Uuid,
    pub(super) entry: Uuid,
}

pub(super) fn room() -> Room {
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let actor = insert_test_actor(&mut db, world, scene, gm);
    let entry = insert_test_lore_entry(&mut db, world, gm);
    Room {
        state: test_app_state(),
        gm,
        world,
        scene,
        actor,
        entry,
    }
}

fn person(user: Uuid) -> Caller {
    Caller::person(user, false)
}

pub(super) fn code(e: &async_graphql::Error) -> String {
    crate::image_generation::tests::code(e)
}

impl Room {
    pub(super) async fn set_kind(&self, kind: &str) {
        sqlx::query!(
            "UPDATE world_lore_entries SET kind = $2 WHERE id = $1",
            self.entry,
            kind
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
    }

    pub(super) fn member(&self) -> Uuid {
        let mut db = test_db();
        let user = insert_test_user(&mut db);
        insert_test_world_member(&mut db, self.world, user, "Player");
        user
    }

    pub(super) async fn grant_actor(&self, user: Uuid) {
        sqlx::query!(
            "INSERT INTO world_actor_permissions
                 (id, actor_id, user_id, level, created_at, updated_at)
             VALUES ($1, $2, $3, 'Editor', now(), now())",
            Uuid::now_v7(),
            self.actor,
            user
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
    }

    pub(super) async fn grant_lore(&self, user: Uuid) {
        sqlx::query!(
            "INSERT INTO world_lore_permissions
                 (id, lore_entry_id, world_member_user_id, level, created_at, updated_at)
             VALUES ($1, $2, $3, 'Editor', now(), now())",
            Uuid::now_v7(),
            self.entry,
            user
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
    }

    /// A player bound to the room's character, as the players section does.
    pub(super) async fn holder(&self) -> Uuid {
        let user = self.member();
        let member = sqlx::query_scalar!(
            "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
            self.world,
            user
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap();
        sqlx::query!(
            "UPDATE world_actors SET actor_type = 'character', is_npc = false WHERE id = $1",
            self.actor
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
        set_player_character_binding_impl(
            &self.state,
            self.gm,
            false,
            self.world,
            member,
            Some(self.actor),
        )
        .await
        .expect("bound");
        user
    }

    pub(super) async fn sheet_of(&self, actor_id: Uuid) -> Version {
        store::approve(
            &self.state,
            &Owner::Sheet {
                actor_id,
                subject: "a tall woman".into(),
                depicted: Depicted::from_row(Some("something_else"), Some("a construct".into())),
            },
            None,
            tiny_png_bytes(),
            self.gm,
        )
        .await
        .expect("a sheet")
    }

    pub(super) async fn sheet(&self) -> Version {
        self.sheet_of(self.actor).await
    }

    pub(super) async fn empty_view(&self, name: &str) -> Uuid {
        let mut conn = self.state.pg.acquire().await.unwrap();
        store::add_view(&mut conn, self.entry, name, "Two chairs", self.gm)
            .await
            .expect("a view")
    }

    pub(super) async fn view(&self, name: &str) -> (Uuid, Version) {
        let id = self.empty_view(name).await;
        let version = store::approve(
            &self.state,
            &Owner::View { view_id: id },
            None,
            tiny_png_bytes(),
            self.gm,
        )
        .await
        .expect("a view's picture");
        (id, version)
    }

    pub(super) async fn check(
        &self,
        who: Caller,
        asked: &[(Kind, Uuid)],
    ) -> GraphQLResult<uses::Checked> {
        let mut conn = self.state.pg.acquire().await.unwrap();
        uses::check(&mut conn, who, self.world, asked, "By the fire").await
    }

    /// A waiting job of `who`'s that uses `asked`.
    pub(super) async fn job(&self, who: Uuid, asked: &[(Kind, Uuid)]) -> Uuid {
        let checked = self.check(person(who), asked).await.expect("allowed");
        let id = Uuid::now_v7();
        let mut conn = self.state.pg.acquire().await.unwrap();
        sqlx::query!(
            "INSERT INTO image_generation_jobs
               (id, world_id, target_kind, target_id, target_role, requested_by,
                requested_by_name, prompt, painted_prompt, shape, width, height, state,
                deadline_at)
             VALUES ($1, $2, 'actor', $3, 'portrait', $4, 'Someone', 'By the fire', $5,
                     'portrait', 512, 768, 'waiting', now() + interval '1 hour')",
            id,
            self.world,
            self.actor,
            who,
            checked.painted_prompt
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        uses::insert(&mut conn, id, &checked.uses, who)
            .await
            .unwrap();
        id
    }

    pub(super) async fn end(&self, job: Uuid) {
        sqlx::query!(
            "UPDATE image_generation_jobs SET state = 'cancelled', finished_at = now()
             WHERE id = $1",
            job
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
    }

    pub(super) async fn recheck(&self, who: Uuid, job: Uuid) -> Result<(), uses::Gone> {
        let mut conn = self.state.pg.acquire().await.unwrap();
        uses::recheck(&mut conn, person(who), job).await.unwrap()
    }

    pub(super) async fn key(&self, version: Uuid) -> String {
        sqlx::query_scalar!(
            "SELECT object_key FROM picture_reference_versions WHERE id = $1",
            version
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap()
    }

    pub(super) async fn stored(&self, key: &str) -> bool {
        let cfg = RustFsConfig::resolve(&self.state).await;
        rustfs::read_object(&cfg, key).await.is_ok()
    }

    pub(super) async fn take_down(&self, version: Uuid) {
        take_down(&self.state, self.world, self.gm, version).await;
    }
}

/// A claimant's complete notice about one approved picture.
pub(super) async fn notice_about(state: &AppState, version: Uuid) -> GraphQLModerationCase {
    submit_takedown_notice_impl(
        state,
        SubmitTakedownNoticeInput {
            entity_type: ModerationEntityType::PictureReference,
            entity_id: version,
            claimant_name: "Claimant".into(),
            claimant_contact: "claimant@example.test".into(),
            copyrighted_work_description: "A work.".into(),
            infringing_material_location: "A picture.".into(),
            good_faith_statement: true,
            accuracy_statement: true,
            signature: "Claimant".into(),
        },
    )
    .await
    .expect("filed")
}

/// A moderator takes one approved picture down.
pub(crate) async fn take_down(state: &AppState, world: Uuid, account: Uuid, version: Uuid) {
    sqlx::query!(
        "INSERT INTO content_moderation_actions
             (case_id, action_type, entity_type, entity_id, world_id, account_id,
              claimant_name, claimant_contact, copyrighted_work_description,
              infringing_material_location, good_faith_statement, accuracy_statement,
              signature, validity_result)
         VALUES ($1, 'content_disabled', $2, $3, $4, $5, 'Claimant',
                 'claimant@example.test', 'A work.', 'A picture.', true, true,
                 'Claimant', 'valid')",
        Uuid::now_v7(),
        ENTITY_TYPE,
        version,
        world,
        account
    )
    .execute(&state.pg)
    .await
    .unwrap();
}

async fn sheet_answer(room: &Room, who: Caller) -> Result<(), ImageryRefusal> {
    let mut conn = room.state.pg.acquire().await.unwrap();
    may_change_sheet(&mut conn, who, room.actor).await.unwrap()
}

async fn views_answer(room: &Room, who: Caller) -> bool {
    let mut conn = room.state.pg.acquire().await.unwrap();
    may_change_views(&mut conn, who, room.entry).await.unwrap()
}

// --- Who may (FR-003) --------------------------------------------------------

#[tokio::test]
async fn who_may_change_a_sheet() {
    let room = room();
    assert_eq!(sheet_answer(&room, person(room.gm)).await, Ok(()));

    let editor = room.member();
    assert!(sheet_answer(&room, person(editor)).await.is_err());
    room.grant_actor(editor).await;
    assert_eq!(sheet_answer(&room, person(editor)).await, Ok(()));

    let holder = room.holder().await;
    assert_eq!(sheet_answer(&room, person(holder)).await, Ok(()));
    set_actor_art_locked_impl(&room.state, room.gm, false, room.actor, true)
        .await
        .unwrap();
    assert_eq!(
        sheet_answer(&room, person(holder)).await,
        Err(ImageryRefusal::Locked)
    );
    assert_eq!(sheet_answer(&room, person(room.gm)).await, Ok(()));

    let stranger = insert_test_user(&mut test_db());
    assert_eq!(
        sheet_answer(&room, person(stranger)).await,
        Err(ImageryRefusal::NotHolder)
    );
}

#[tokio::test]
async fn who_may_change_views() {
    let room = room();
    assert!(views_answer(&room, person(room.gm)).await);
    let editor = room.member();
    assert!(!views_answer(&room, person(editor)).await);
    room.grant_lore(editor).await;
    assert!(views_answer(&room, person(editor)).await);
    let stranger = insert_test_user(&mut test_db());
    assert!(!views_answer(&room, person(stranger)).await);
}

#[tokio::test]
async fn a_connection_as_one_character_reaches_its_sheet_and_no_views() {
    let room = room();
    let other = insert_test_actor(&mut test_db(), room.world, room.scene, room.gm);
    let as_character = |only| Caller {
        only_actor: Some(only),
        ..person(room.gm)
    };
    assert_eq!(sheet_answer(&room, as_character(room.actor)).await, Ok(()));
    assert!(sheet_answer(&room, as_character(other)).await.is_err());
    assert!(!views_answer(&room, as_character(room.actor)).await);
}

// --- The one refusal (FR-021) --------------------------------------------------

#[tokio::test]
async fn every_unusable_reference_is_refused_in_the_same_words() {
    let room = room();
    room.set_kind(PLACE_KIND).await;
    let gm = person(room.gm);
    let stranger = person(room.member());
    let mut answers = Vec::new();

    // Absent, and there without a picture.
    for kind in [Kind::Sheet, Kind::View] {
        answers.push(room.check(gm, &[(kind, Uuid::now_v7())]).await);
    }
    answers.push(room.check(gm, &[(Kind::Sheet, room.actor)]).await);
    let empty = room.empty_view("the door").await;
    answers.push(room.check(gm, &[(Kind::View, empty)]).await);

    // There, and not theirs.
    let sheet = room.sheet().await;
    let (view, picture) = room.view("the hearth").await;
    room.check(gm, &[(Kind::Sheet, room.actor), (Kind::View, view)])
        .await
        .expect("the Game Master may use both");
    answers.push(room.check(stranger, &[(Kind::Sheet, room.actor)]).await);
    answers.push(room.check(stranger, &[(Kind::View, view)]).await);

    // In another world of the same Game Master's.
    let elsewhere = insert_test_world(&mut test_db(), room.gm);
    {
        let mut conn = room.state.pg.acquire().await.unwrap();
        for one in [(Kind::Sheet, room.actor), (Kind::View, view)] {
            answers.push(uses::check(&mut conn, gm, elsewhere, &[one], "x").await);
        }
    }

    // No longer a location.
    room.set_kind("person").await;
    answers.push(room.check(gm, &[(Kind::View, view)]).await);
    room.set_kind(PLACE_KIND).await;
    room.check(gm, &[(Kind::View, view)])
        .await
        .expect("it returns with the kind");

    // Taken down.
    room.take_down(sheet.id).await;
    room.take_down(picture.id).await;
    answers.push(room.check(gm, &[(Kind::Sheet, room.actor)]).await);
    answers.push(room.check(gm, &[(Kind::View, view)]).await);

    // Removed.
    store::remove_sheet(&room.state, room.actor, room.gm)
        .await
        .unwrap();
    answers.push(room.check(gm, &[(Kind::Sheet, room.actor)]).await);

    for (n, answer) in answers.into_iter().enumerate() {
        let e = answer.expect_err("refused");
        assert_eq!(e.message, UNAVAILABLE_MESSAGE, "answer {n}");
        assert_eq!(code(&e), "REFERENCE_NOT_AVAILABLE", "answer {n}");
        let told = serde_json::to_value(e.extensions.as_ref().unwrap()).unwrap();
        assert_eq!(told.as_object().unwrap().len(), 1, "only the code");
    }
}

// --- Limits (FR-001, FR-010) -----------------------------------------------------

#[tokio::test]
async fn at_most_three_characters_and_one_place_each_once() {
    let room = room();
    room.set_kind(PLACE_KIND).await;
    let mut actors = vec![(Kind::Sheet, room.actor)];
    for _ in 0..3 {
        let actor = insert_test_actor(&mut test_db(), room.world, room.scene, room.gm);
        actors.push((Kind::Sheet, actor));
    }
    for (_, actor) in &actors {
        room.sheet_of(*actor).await;
    }
    let (first, _) = room.view("one").await;
    let (second, _) = room.view("two").await;
    let gm = person(room.gm);

    let full = [actors[0], (Kind::View, first), actors[1], actors[2]];
    let checked = room.check(gm, &full).await.expect("three and one");
    let kinds: Vec<Kind> = checked.uses.iter().map(|u| u.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Sheet, Kind::Sheet, Kind::Sheet, Kind::View],
        "in the order the words count them"
    );

    for asked in [
        actors.clone(),
        vec![(Kind::View, first), (Kind::View, second)],
        vec![actors[0], actors[0]],
    ] {
        let e = room.check(gm, &asked).await.expect_err("too many");
        assert_eq!(code(&e), "TOO_MANY_REFERENCES");
    }
    let e = room
        .check(gm, &[(Kind::Portrait, room.actor)])
        .await
        .expect_err("not a reference to ask for");
    assert_eq!(code(&e), "BAD_INPUT");
}

#[tokio::test]
async fn a_location_has_at_most_twelve_views_with_names_of_their_own() {
    let room = room();
    let mut conn = room.state.pg.acquire().await.unwrap();
    let e = store::add_view(&mut conn, room.entry, "x", "y", room.gm)
        .await
        .expect_err("a note has no views");
    assert_eq!(code(&e), "NOT_A_PLACE");
    drop(conn);
    room.set_kind(PLACE_KIND).await;
    for n in 0..MAX_VIEWS {
        room.empty_view(&format!("view {n}")).await;
    }
    let mut conn = room.state.pg.acquire().await.unwrap();
    let e = store::add_view(&mut conn, room.entry, "one more", "y", room.gm)
        .await
        .expect_err("a thirteenth");
    assert_eq!(code(&e), "TOO_MANY_VIEWS");
    drop(conn);
    let view = sqlx::query_scalar!(
        "DELETE FROM lore_place_views WHERE lore_entry_id = $1 AND position = 3 RETURNING id",
        room.entry
    )
    .fetch_one(&room.state.pg)
    .await;
    assert!(view.is_ok());
    let mut conn = room.state.pg.acquire().await.unwrap();
    let e = store::add_view(&mut conn, room.entry, "VIEW 0", "y", room.gm)
        .await
        .expect_err("a name twice");
    assert_eq!(code(&e), "BAD_INPUT");
}

#[test]
fn text_is_trimmed_and_measured_in_characters() {
    assert_eq!(text("It", "  é ", 1).unwrap(), "é");
    assert_eq!(code(&text("It", " ", 5).unwrap_err()), "BAD_INPUT");
    assert_eq!(code(&text("It", "éé", 1).unwrap_err()), "BAD_INPUT");
}

// --- Versions (FR-005, research R9) ------------------------------------------------

#[tokio::test]
async fn a_new_sheet_is_for_later_pictures_only() {
    let room = room();
    let first = room.sheet().await;
    let first_key = room.key(first.id).await;
    let waiting = room.job(room.gm, &[(Kind::Sheet, room.actor)]).await;
    let second = room.sheet().await;
    assert_eq!((first.version, second.version), (1, 2));

    let now = room
        .check(person(room.gm), &[(Kind::Sheet, room.actor)])
        .await
        .unwrap();
    assert_eq!(now.uses[0].version_id, Some(second.id));

    // The waiting job keeps the one it was asked with, picture and all.
    store::sweep(&room.state).await.unwrap();
    assert_eq!(room.recheck(room.gm, waiting).await, Ok(()));
    assert!(room.stored(&first_key).await);

    // Nothing waits on it any more.
    room.end(waiting).await;
    store::sweep(&room.state).await.unwrap();
    assert!(!room.stored(&first_key).await);
    assert!(room.stored(&room.key(second.id).await).await);
}

#[tokio::test]
async fn removing_a_sheet_deletes_its_pictures_and_ends_waiting_jobs() {
    let room = room();
    let first = room.sheet().await;
    let old = room.job(room.gm, &[(Kind::Sheet, room.actor)]).await;
    let second = room.sheet().await;
    let keys = [room.key(first.id).await, room.key(second.id).await];

    assert!(
        store::remove_sheet(&room.state, room.actor, room.gm)
            .await
            .unwrap()
    );
    for key in &keys {
        assert!(!room.stored(key).await);
    }
    let gone = room.recheck(room.gm, old).await.expect_err("removed");
    assert_eq!(gone.name.as_deref(), Some("Test Actor"));

    assert!(
        !store::remove_sheet(&room.state, room.actor, room.gm)
            .await
            .unwrap(),
        "there is none left"
    );
    // Numbers are never used twice, so a record stays true.
    assert_eq!(room.sheet().await.version, 3);
}

#[tokio::test]
async fn removing_a_view_keeps_what_a_job_says_of_it() {
    let room = room();
    room.set_kind(PLACE_KIND).await;
    let (view, picture) = room.view("the hearth").await;
    let key = room.key(picture.id).await;
    let job = room.job(room.gm, &[(Kind::View, view)]).await;
    assert!(store::remove_view(&room.state, view).await.unwrap());
    assert!(!room.stored(&key).await);
    assert!(!store::remove_view(&room.state, view).await.unwrap());

    let row = sqlx::query!(
        "SELECT kind, version_id, version FROM image_generation_references WHERE job_id = $1",
        job
    )
    .fetch_one(&room.state.pg)
    .await
    .unwrap();
    assert_eq!(
        (row.kind.as_str(), row.version_id, row.version),
        ("view", None, Some(1))
    );
    assert!(room.recheck(room.gm, job).await.is_err());
}

#[tokio::test]
async fn a_generated_view_takes_the_words_it_was_drawn_from() {
    let room = room();
    room.set_kind(PLACE_KIND).await;
    let view = room.empty_view("the hearth").await;
    store::approve(
        &room.state,
        &Owner::View { view_id: view },
        Some("Three chairs"),
        tiny_png_bytes(),
        room.gm,
    )
    .await
    .unwrap();
    let words = sqlx::query_scalar!("SELECT words FROM lore_place_views WHERE id = $1", view)
        .fetch_one(&room.state.pg)
        .await
        .unwrap();
    assert_eq!(words, "Three chairs");
}

#[tokio::test]
async fn an_unusable_picture_changes_nothing() {
    let room = room();
    let first = room.sheet().await;
    let e = store::approve(
        &room.state,
        &Owner::Sheet {
            actor_id: room.actor,
            subject: "someone else".into(),
            depicted: None,
        },
        None,
        b"not a picture".to_vec(),
        room.gm,
    )
    .await
    .expect_err("refused");
    assert_eq!(code(&e), "UNUSABLE_PICTURE");
    let sheet = sqlx::query!(
        "SELECT subject, current_version_id FROM actor_reference_sheets WHERE actor_id = $1",
        room.actor
    )
    .fetch_one(&room.state.pg)
    .await
    .unwrap();
    assert_eq!(sheet.subject, "a tall woman");
    assert_eq!(sheet.current_version_id, Some(first.id));
}

// --- Objects (research R8, FR-033) --------------------------------------------------

#[tokio::test]
async fn an_object_stays_while_another_row_names_it() {
    let room = room();
    let sheet = room.sheet().await;
    let key = room.key(sheet.id).await;
    let copy = insert_test_actor(&mut test_db(), room.world, room.scene, room.gm);
    sqlx::query!(
        "INSERT INTO actor_reference_sheets (actor_id, subject) VALUES ($1, 'a tall woman')",
        copy
    )
    .execute(&room.state.pg)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO picture_reference_versions
             (id, world_id, actor_id, version, object_key, width, height, byte_size)
         SELECT $1, world_id, $2, 1, object_key, width, height, byte_size
         FROM picture_reference_versions WHERE id = $3",
        Uuid::now_v7(),
        copy,
        sheet.id
    )
    .execute(&room.state.pg)
    .await
    .unwrap();

    store::remove_sheet(&room.state, room.actor, room.gm)
        .await
        .unwrap();
    assert!(room.stored(&key).await, "the copy still has it");
    store::remove_sheet(&room.state, copy, room.gm)
        .await
        .unwrap();
    assert!(!room.stored(&key).await);
}

#[tokio::test]
async fn pictures_go_with_their_character_and_their_entry() {
    let room = room();
    room.set_kind(PLACE_KIND).await;
    let sheet = room.sheet().await;
    let (_, picture) = room.view("the hearth").await;
    let keys = [room.key(sheet.id).await, room.key(picture.id).await];
    sqlx::query!("DELETE FROM world_actors WHERE id = $1", room.actor)
        .execute(&room.state.pg)
        .await
        .unwrap();
    sqlx::query!("DELETE FROM world_lore_entries WHERE id = $1", room.entry)
        .execute(&room.state.pg)
        .await
        .unwrap();
    store::sweep(&room.state).await.unwrap();
    for key in &keys {
        assert!(!room.stored(key).await);
    }
    let left = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM picture_reference_versions WHERE world_id = $1"#,
        room.world
    )
    .fetch_one(&room.state.pg)
    .await
    .unwrap();
    assert_eq!(left, 0);
}

// --- Checked again (FR-022) ------------------------------------------------------------

#[tokio::test]
async fn rights_lost_after_asking_end_the_job_without_a_name() {
    let room = room();
    room.sheet().await;
    let holder = room.holder().await;
    let job = room.job(holder, &[(Kind::Sheet, room.actor)]).await;
    assert_eq!(room.recheck(holder, job).await, Ok(()));
    set_actor_art_locked_impl(&room.state, room.gm, false, room.actor, true)
        .await
        .unwrap();
    let gone = room.recheck(holder, job).await.expect_err("locked");
    assert_eq!(gone.name, None);
    assert!(!gone.message().contains("Test Actor"));
}

#[tokio::test]
async fn a_reference_taken_down_after_asking_ends_the_job() {
    let room = room();
    room.set_kind(PLACE_KIND).await;
    let (view, picture) = room.view("the hearth").await;
    let job = room.job(room.gm, &[(Kind::View, view)]).await;
    // A change of kind alone does not: the job was asked for before it.
    room.set_kind("person").await;
    assert_eq!(room.recheck(room.gm, job).await, Ok(()));
    room.take_down(picture.id).await;
    let gone = room.recheck(room.gm, job).await.expect_err("taken down");
    assert_eq!(gone.name.as_deref(), Some("the hearth"));
}

#[tokio::test]
async fn a_job_without_references_passes() {
    let room = room();
    let job = room.job(room.gm, &[]).await;
    assert_eq!(room.recheck(room.gm, job).await, Ok(()));
}
