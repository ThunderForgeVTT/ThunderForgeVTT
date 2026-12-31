//! Spec 129 T060 (FR-020, SC-004): a player who sees a character and a place
//! learns by no path that they have reference pictures. What they read and
//! hear is the same before and after, and what they try is refused as it is
//! for something that does not exist. Copies are in `copy_tests`, the record
//! of a painted picture in `tests_several`, an assistant's tools in
//! `tests_references_mcp`. A child of `image_generation::tests`, for its
//! helpers.

use axum::Extension;
use axum::body::Body;
use axum::http::Request as HttpRequest;
use tower::ServiceExt;

use super::*;
use crate::picture_references::{PLACE_KIND, serve};
use crate::sharing::tests::{answer, data, gql, make, someone};
use crate::test_support::pg::{
    insert_test_actor, insert_test_lore_entry, insert_test_scene_named, insert_test_user,
    insert_test_world_member, test_db,
};

/// All a player's screens read of the character, the place and Generate.
async fn screens(t: &Table, player: Uuid, entry: Uuid) -> Value {
    let (world, actor) = (t.world, t.actor);
    let doc = format!(
        r#"{{
          worldActors(worldId: "{world}") {{ id label description updatedAt }}
          actorImages(actorId: "{actor}") {{ id role assetId url generated generatedPictureId }}
          worldLoreEntries(worldId: "{world}") {{ id title currentRevisionId updatedAt }}
          loreEntryImages(loreEntryId: "{entry}") {{ id }}
          ofActor: imageGenerationStatus(worldId: "{world}",
            target: {{ kind: ACTOR, id: "{actor}", role: "portrait" }}) {{ suggestedReferences {{ kind id name }} }}
          ofEntry: imageGenerationStatus(worldId: "{world}",
            target: {{ kind: LORE_ENTRY, id: "{entry}" }}) {{ suggestedReferences {{ kind id name }} }}
        }}"#
    );
    data(gql(&t.state, player, &doc).await)
}

/// What the world has been told, which is what live updates carry.
async fn told(t: &Table) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM world_events WHERE world_id = $1"#,
        t.world
    )
    .fetch_one(&t.state.pg)
    .await
    .unwrap()
}

async fn fetched(t: &Table, who: Uuid, version: Uuid) -> (StatusCode, Vec<u8>) {
    let response = serve::router()
        .layer(Extension(someone(who)))
        .with_state(t.state.clone())
        .oneshot(
            HttpRequest::builder()
                .uri(format!("/picture-references/{version}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, bytes.to_vec())
}

fn id_at(value: &Value) -> Uuid {
    value.as_str().expect("an id").parse().unwrap()
}

/// Draws and approves, as the Game Master; the job's id.
async fn drawn(t: &Table, key: &str, target: &str) -> Uuid {
    let doc = format!(
        r#"mutation {{ generateImage(input: {{ {target}, prompt: "Grey cloak" }}) {{ id }} }}"#
    );
    let job = id_at(&data(gql(&t.state, t.gm, &doc).await)["generateImage"]["id"]);
    make(&t.state, key, job).await;
    accept::accept(&t.state, t.gm, false, None, job, false)
        .await
        .expect("approved");
    job
}

#[test]
fn a_player_learns_nothing_of_references_by_any_path() {
    let mut vars = on();
    vars.push(("THUNDERFORGE_FEATURE_PICTURE_REFERENCES", Some("true")));
    with(&vars, || async {
        let t = table();
        let (entry, player, own) = {
            let mut db = test_db();
            let entry = insert_test_lore_entry(&mut db, t.world, t.gm);
            let player = insert_test_user(&mut db);
            insert_test_world_member(&mut db, t.world, player, "Player");
            let scene = insert_test_scene_named(&mut db, t.world, t.gm, "Yard");
            let own = insert_test_actor(&mut db, t.world, scene, t.gm);
            (entry, player, own)
        };
        sqlx::query!(
            "UPDATE world_lore_entries SET kind = $2, hidden = false WHERE id = $1",
            entry,
            PLACE_KIND
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        sqlx::query!(
            "UPDATE world_actors SET is_public = true, visible_to_players = true WHERE id = $1",
            t.actor
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        // A character of the player's own, to paint something for.
        sqlx::query!(
            "INSERT INTO world_actor_permissions
                 (id, actor_id, user_id, level, created_at, updated_at)
             VALUES ($1, $2, $3, 'Editor', now(), now())",
            Uuid::now_v7(),
            own,
            player
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let (_, key) = connected_key(&t.state, t.gm).await;
        connected_key(&t.state, player).await;

        let before = screens(&t, player, entry).await;
        let told_before = told(&t).await;
        // The player does see both, so sameness below means something.
        let sees = |list: &str, id: Uuid| {
            let rows = before[list].as_array().unwrap();
            rows.iter().any(|r| r["id"] == json!(id))
        };
        assert!(sees("worldActors", t.actor));
        assert!(sees("worldLoreEntries", entry));

        // The Game Master gives both their references.
        let add = format!(
            r#"mutation {{ addPlaceView(entryId: "{entry}", name: "The gate", words: "Oak") {{ id }} }}"#
        );
        let view = id_at(&data(gql(&t.state, t.gm, &add).await)["addPlaceView"]["id"]);
        let sheet_job = drawn(
            &t,
            &key,
            &format!(
                r#"target: {{ kind: ACTOR_SHEET, id: "{}" }}, subject: "a tall woman", depictedAs: WOMAN"#,
                t.actor
            ),
        )
        .await;
        let view_job = drawn(
            &t,
            &key,
            &format!(r#"target: {{ kind: PLACE_VIEW, id: "{view}" }}"#),
        )
        .await;

        // Screens and live updates.
        assert_eq!(screens(&t, player, entry).await, before);
        assert_eq!(told(&t).await, told_before);

        // Direct picture links.
        let versions = sqlx::query_scalar!(
            "SELECT id FROM picture_reference_versions WHERE actor_id = $1 OR view_id = $2",
            t.actor,
            view
        )
        .fetch_all(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(versions.len(), 2);
        let absent = fetched(&t, player, Uuid::now_v7()).await;
        assert_eq!(absent.0, StatusCode::NOT_FOUND);
        for version in &versions {
            assert_eq!(fetched(&t, t.gm, *version).await.0, StatusCode::OK);
            assert_eq!(fetched(&t, player, *version).await, absent);
        }

        // Every operation that takes an id says what it says of no such id.
        let using = |kind: &str, id: Uuid| {
            format!(
                r#"mutation {{ generateImage(input: {{ prompt: "x",
                     target: {{ kind: ACTOR, id: "{own}", role: "portrait" }},
                     references: [{{ kind: {kind}, id: "{id}" }}] }}) {{ id }} }}"#
            )
        };
        type Doc<'a> = Box<dyn Fn(Uuid) -> String + 'a>;
        let tries: Vec<(Uuid, Doc)> = vec![
            (
                t.actor,
                Box::new(|id| {
                    format!(
                        r#"{{ actorReferenceSheet(actorId: "{id}") {{ subject picture {{ versionId }} }} }}"#
                    )
                }),
            ),
            (
                entry,
                Box::new(|id| format!(r#"{{ placeViews(entryId: "{id}") {{ id name }} }}"#)),
            ),
            (
                t.actor,
                Box::new(|id| {
                    format!(r#"mutation {{ removeActorReferenceSheet(actorId: "{id}") }}"#)
                }),
            ),
            (
                view,
                Box::new(|id| format!(r#"mutation {{ removePlaceView(id: "{id}") }}"#)),
            ),
            (
                view,
                Box::new(|id| {
                    format!(
                        r#"mutation {{ updatePlaceView(id: "{id}", name: "a", words: "b") {{ id }} }}"#
                    )
                }),
            ),
            (t.actor, Box::new(|id| using("SHEET", id))),
            (view, Box::new(|id| using("VIEW", id))),
        ];
        // Reports name pictures by job or stored id; neither is one to them.
        let reports = [sheet_job, view_job].into_iter().chain(versions).map(|id| {
            let doc: Doc = Box::new(|id| {
                format!(r#"mutation {{ reportGeneratedPicture(pictureId: "{id}", reason: "x") }}"#)
            });
            (id, doc)
        });
        for (id, doc) in tries.into_iter().chain(reports) {
            let nobody = Uuid::now_v7();
            let real = answer(&gql(&t.state, player, &doc(id)).await, id);
            let none = answer(&gql(&t.state, player, &doc(nobody)).await, nobody);
            assert_eq!(real, none, "{}", doc(id));
            if doc(id).contains("references:") {
                assert!(real.1.contains("REFERENCE_NOT_AVAILABLE"), "{real:?}");
            }
        }

        // Nor by taking them away again.
        let remove = format!(
            r#"mutation {{ removeActorReferenceSheet(actorId: "{}") removePlaceView(id: "{view}") }}"#,
            t.actor
        );
        data(gql(&t.state, t.gm, &remove).await);
        assert_eq!(screens(&t, player, entry).await, before);
        assert_eq!(told(&t).await, told_before);
    });
}
