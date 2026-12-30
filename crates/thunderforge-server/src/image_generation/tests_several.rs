//! Spec 129 US3: several characters and one place in a picture, what its
//! record says of them, and the question before players see someone hidden.
//! A child of `tests`, for its helpers.

use super::super::admission;
use super::references::{
    editor, from_sheet, hello, key_named, next, on_with_references, sharing_too, sheet,
};
use super::*;
use crate::graphql::mutations_lore::{CreateLoreEntryInput, create_lore_entry_impl};
use crate::picture_references::ask::Drawing;
use crate::picture_references::store::{self, Owner};
use crate::picture_references::uses::Kind;
use crate::sharing::tests::{cast, data, gql, shared_with};

/// Another character of the table, called `name`, with an approved sheet.
async fn character(t: &Table, name: &str) -> Uuid {
    let id = {
        let mut db = test_db();
        let scene = crate::test_support::pg::insert_test_scene_named(&mut db, t.world, t.gm, name);
        insert_test_actor(&mut db, t.world, scene, t.gm)
    };
    sqlx::query!("UPDATE world_actors SET label = $2 WHERE id = $1", id, name)
        .execute(&t.state.pg)
        .await
        .unwrap();
    sheet(&t.state, id, t.gm).await;
    id
}

async fn entry(t: &Table, title: &str) -> Uuid {
    let input = CreateLoreEntryInput {
        world_id: t.world,
        title: title.into(),
        content: None,
        hidden: None,
    };
    create_lore_entry_impl(&t.state, t.gm, false, input)
        .await
        .unwrap()
        .id
}

/// Views of one new location, each with a picture.
async fn hall(t: &Table, views: &[&str]) -> (Uuid, Vec<Uuid>) {
    let place = entry(t, "The great hall").await;
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = 'location' WHERE id = $1",
        place
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    let mut ids = Vec::new();
    for name in views {
        let view_id = {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            store::add_view(&mut conn, place, name, "Oak and iron", t.gm)
                .await
                .unwrap()
        };
        let owner = Owner::View { view_id };
        store::approve(&t.state, &owner, None, tiny_png_bytes(), t.gm)
            .await
            .unwrap();
        ids.push(view_id);
    }
    (place, ids)
}

/// A picture of `target` painted from `references`.
fn painting(target: Target, references: Vec<(Kind, Uuid)>) -> Request {
    Request {
        target,
        drawing: Drawing {
            references,
            ..Drawing::default()
        },
        ..portrait(Uuid::nil(), "They argue in the great hall")
    }
}

fn lore(id: Uuid) -> Target {
    Target::new(TargetKind::LoreEntry, id, None).unwrap()
}

/// The table's own generator, which paints from references.
async fn generator(t: &Table) -> String {
    let (_, secret) = key_named(&t.state, t.gm, "desktop").await;
    hello(&t.state, &secret, Some("supported")).await;
    secret
}

async fn paint(t: &Table, secret: &str, who: Uuid, request: Request) -> Uuid {
    let job = admit(&t.state, &person(who), request).await.expect("asked");
    let claimed = next(&t.state, secret).await.expect("the job");
    assert_eq!(claimed["id"], json!(job.id));
    let url = claimed["upload"]["url"].as_str().unwrap();
    let (status, body) = put_picture(&t.state, url, "image/png", tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    job.id
}

async fn job_as_read(t: &Table, who: Uuid, job: Uuid) -> Value {
    let doc = format!(
        r#"{{ imageGenerationJob(id: "{job}") {{ hiddenReferences
             references {{ position kind version removed name id }} }} }}"#
    );
    data(gql(&t.state, who, &doc).await)["imageGenerationJob"].clone()
}

// ── FR-010: three and one ──────────────────────────────────────────────

#[test]
fn three_characters_are_carried_in_the_order_asked_and_the_place_last() {
    with(&on_with_references(), || async {
        let t = table();
        let secret = generator(&t).await;
        let (place, views) = hall(&t, &["the dais"]).await;
        let mut cast = Vec::new();
        for name in ["Anwen", "Brakk", "Corin"] {
            cast.push(character(&t, name).await);
        }
        let asked = vec![
            (Kind::View, views[0]),
            (Kind::Sheet, cast[0]),
            (Kind::Sheet, cast[1]),
            (Kind::Sheet, cast[2]),
        ];
        let job = admit(&t.state, &person(t.gm), painting(lore(place), asked))
            .await
            .expect("asked");
        let claimed = next(&t.state, &secret).await.expect("the job");
        assert_eq!(claimed["references"].as_array().map(Vec::len), Some(4));

        let read = job_as_read(&t, t.gm, job.id).await;
        let used = read["references"].as_array().unwrap();
        let order: Vec<_> = used
            .iter()
            .map(|r| (r["position"].as_i64().unwrap(), r["name"].as_str().unwrap()))
            .collect();
        assert_eq!(
            order,
            [(1, "Anwen"), (2, "Brakk"), (3, "Corin"), (4, "the dais")]
        );
        assert_eq!(used[0]["kind"], "SHEET");
        assert_eq!(used[0]["id"], json!(cast[0]));
        assert_eq!(used[3]["kind"], "VIEW");
        assert_eq!(used[3]["id"], json!(views[0]));
        assert!(
            used.iter()
                .all(|r| r["version"] == 1 && r["removed"] == false)
        );
    });
}

#[test]
fn a_fourth_character_a_second_view_and_a_repeat_are_refused() {
    with(&on_with_references(), || async {
        let t = table();
        generator(&t).await;
        let (place, views) = hall(&t, &["the dais", "the door"]).await;
        let mut cast = Vec::new();
        for name in ["Anwen", "Brakk", "Corin", "Dagna"] {
            cast.push(character(&t, name).await);
        }
        let four = cast.iter().map(|id| (Kind::Sheet, *id)).collect();
        let two_views = views.iter().map(|id| (Kind::View, *id)).collect();
        let twice = vec![(Kind::Sheet, cast[0]), (Kind::Sheet, cast[0])];
        for asked in [four, two_views, twice] {
            let e = admit(&t.state, &person(t.gm), painting(lore(place), asked))
                .await
                .expect_err("too many");
            assert_eq!(code(&e), "TOO_MANY_REFERENCES");
        }
        assert_eq!(jobs_of(&t.state, t.gm).await, 0);
    });
}

// ── FR-030: the record ─────────────────────────────────────────────────

#[test]
fn the_record_names_a_reference_only_to_who_may_change_it() {
    with(&on_with_references(), || async {
        let t = table();
        let secret = generator(&t).await;
        let anwen = character(&t, "Anwen").await;
        let asked = painting(portrait(t.actor, "x").target, vec![(Kind::Sheet, anwen)]);
        let job = paint(&t, &secret, t.gm, asked).await;
        accept::accept(&t.state, t.gm, false, None, job, true)
            .await
            .expect("used");

        // May change the pictured character, and not the one painted from.
        let player = editor(&t).await;
        let record = |who: Uuid| {
            let doc = format!(
                r#"{{ actorImages(actorId: "{}") {{ role generation {{
                     references {{ position kind version removed name id }} }} }} }}"#,
                t.actor
            );
            let state = t.state.clone();
            async move {
                let images = data(gql(&state, who, &doc).await)["actorImages"].clone();
                images[0]["generation"]["references"].clone()
            }
        };
        assert_eq!(
            record(t.gm).await,
            json!([{ "position": 1, "kind": "SHEET", "version": 1, "removed": false,
                     "name": "Anwen", "id": anwen }])
        );
        let only_that_one_was_used = json!([{ "position": 1, "kind": null, "version": null,
            "removed": false, "name": null, "id": null }]);
        assert_eq!(record(player).await, only_that_one_was_used);

        // Replaced: still there, and still version 1. Removed: said so.
        sheet(&t.state, anwen, t.gm).await;
        assert_eq!(record(t.gm).await[0]["version"], 1);
        assert_eq!(record(t.gm).await[0]["removed"], false);
        store::remove_sheet(&t.state, anwen, t.gm).await.unwrap();
        assert_eq!(record(t.gm).await[0]["removed"], true);
        assert_eq!(record(player).await, only_that_one_was_used);

        // The character goes: the record still says one was used.
        sqlx::query!("DELETE FROM world_actors WHERE id = $1", anwen)
            .execute(&t.state.pg)
            .await
            .unwrap();
        assert_eq!(record(t.gm).await, only_that_one_was_used);
    });
}

// ── FR-023: someone hidden, where players would see them ───────────────

async fn shown_to_players(t: &Table, actor: Uuid, shown: bool) {
    sqlx::query!(
        "UPDATE world_actors SET is_npc = true, visible_to_players = $2 WHERE id = $1",
        actor,
        shown
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
}

#[test]
fn a_hidden_character_on_something_players_see_needs_a_yes() {
    with(&on_with_references(), || async {
        let t = table();
        let secret = generator(&t).await;
        let villain = character(&t, "The Hooded One").await;
        shown_to_players(&t, villain, false).await;
        let recap = entry(&t, "The recap").await;
        let asked = || painting(lore(recap), vec![(Kind::Sheet, villain)]);

        let job = paint(&t, &secret, t.gm, asked()).await;
        assert_eq!(job_as_read(&t, t.gm, job).await["hiddenReferences"], true);
        let e = accept::accept(&t.state, t.gm, false, None, job, false)
            .await
            .expect_err("a question first");
        assert_eq!(code(&e), "HIDDEN_REFERENCES");
        assert!(e.message.contains("confirmHidden"), "{}", e.message);
        // Still there to be used, through the same field an assistant calls.
        let doc = format!(
            r#"mutation {{ acceptGeneratedImage(jobId: "{job}", confirmHidden: true) {{ id }} }}"#
        );
        data(gql(&t.state, t.gm, &doc).await);

        // Shown to the players: nothing to ask.
        let job = paint(&t, &secret, t.gm, asked()).await;
        shown_to_players(&t, villain, true).await;
        assert_eq!(job_as_read(&t, t.gm, job).await["hiddenReferences"], false);
        accept::accept(&t.state, t.gm, false, None, job, false)
            .await
            .expect("used");
    });
}

#[test]
fn nothing_is_asked_when_players_do_not_see_the_target() {
    with(&on_with_references(), || async {
        let t = table();
        let secret = generator(&t).await;
        let villain = character(&t, "The Hooded One").await;
        shown_to_players(&t, villain, false).await;
        let notes = entry(&t, "Secret notes").await;
        sqlx::query!(
            "UPDATE world_lore_entries SET hidden = true WHERE id = $1",
            notes
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        // A hidden entry, and the hidden character's own portrait.
        for target in [lore(notes), portrait(villain, "x").target] {
            let asked = painting(target, vec![(Kind::Sheet, villain)]);
            let job = paint(&t, &secret, t.gm, asked).await;
            assert_eq!(job_as_read(&t, t.gm, job).await["hiddenReferences"], false);
            accept::accept(&t.state, t.gm, false, None, job, false)
                .await
                .expect("used");
        }
    });
}

#[test]
fn a_view_of_a_hidden_place_is_asked_about_too() {
    with(&on_with_references(), || async {
        let t = table();
        let secret = generator(&t).await;
        let (place, views) = hall(&t, &["the dais"]).await;
        sqlx::query!(
            "UPDATE world_lore_entries SET hidden = true WHERE id = $1",
            place
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let cover = Target::new(TargetKind::World, t.world, Some("header".into())).unwrap();
        let job = paint(
            &t,
            &secret,
            t.gm,
            painting(cover, vec![(Kind::View, views[0])]),
        )
        .await;
        let e = accept::accept(&t.state, t.gm, false, None, job, false)
            .await
            .expect_err("a question first");
        assert_eq!(code(&e), "HIDDEN_REFERENCES");
    });
}

// ── T051: what a sharer sees (FR-025) ──────────────────────────────────

#[test]
fn a_sharer_sees_how_many_references_and_nothing_of_them() {
    with(&sharing_too(), || async {
        let c = cast().await;
        let share = shared_with(&c, "WAITS_FOR_APPROVAL", None, "WHAT_THEY_MAY_CHANGE", true).await;
        sheet(&c.t.state, c.t.actor, c.t.gm).await;
        hello(&c.t.state, &c.ka_secret, Some("supported")).await;
        admission::admit_through(
            &c.t.state,
            &person(c.b),
            from_sheet(c.t.actor, "at dusk"),
            Some(share),
        )
        .await
        .expect("asked");
        let doc = "{ pendingSharedRequests { prompt referenceCount } }";
        let seen = data(gql(&c.t.state, c.t.gm, doc).await);
        assert_eq!(
            seen["pendingSharedRequests"],
            json!([{ "prompt": "at dusk", "referenceCount": 1 }])
        );
        // The type has no other field about them.
        let doc = r#"{ __type(name: "PendingSharedRequest") { fields { name } } }"#;
        let fields = data(gql(&c.t.state, c.t.gm, doc).await)["__type"]["fields"].to_string();
        assert_eq!(fields.matches("eference").count(), 1, "{fields}");
    });
}
