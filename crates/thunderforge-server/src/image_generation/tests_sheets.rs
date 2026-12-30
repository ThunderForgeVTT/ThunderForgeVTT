//! Spec 129 US1: a character's sheet is drawn, approved, replaced and
//! removed, by whoever may set the character's art and nobody else, and is
//! offered for the character's next picture. A child of `tests`, for its
//! helpers.

use super::*;
use crate::picture_references::ask::Drawing;
use crate::picture_references::uses::Kind;
use crate::sharing::tests::{claim, data, gql, make, member_with_character, player_cast};
use crate::test_support::tiny_png_bytes;

fn on_with_references() -> Vec<(&'static str, Option<&'static str>)> {
    let mut vars = on();
    vars.push(("THUNDERFORGE_FEATURE_PICTURE_REFERENCES", Some("true")));
    vars
}

const SHEET: &str = "subject suggestedWords hasPortrait picture { versionId version url }";

async fn read(state: &AppState, user: Uuid, actor: Uuid) -> async_graphql::Response {
    let doc = format!(r#"{{ actorReferenceSheet(actorId: "{actor}") {{ {SHEET} }} }}"#);
    gql(state, user, &doc).await
}

async fn sheet_of(t: &Table, user: Uuid) -> Value {
    data(read(&t.state, user, t.actor).await)["actorReferenceSheet"].clone()
}

async fn suggested(t: &Table, user: Uuid) -> Value {
    let doc = format!(
        r#"{{ imageGenerationStatus(worldId: "{}", target: {{ kind: ACTOR, id: "{}" }}) {{
             suggestedReferences {{ kind id name picture {{ versionId }} }} }} }}"#,
        t.world, t.actor
    );
    data(gql(&t.state, user, &doc).await)["imageGenerationStatus"]["suggestedReferences"].clone()
}

/// Asks through GraphQL, as the dialog does.
async fn ask(state: &AppState, user: Uuid, actor: Uuid, rest: &str) -> async_graphql::Response {
    let doc = format!(
        r#"mutation {{ generateImage(input: {{
             target: {{ kind: ACTOR_SHEET, id: "{actor}" }}, prompt: "Grey cloak", {rest}
           }}) {{ id }} }}"#
    );
    gql(state, user, &doc).await
}

async fn asked(t: &Table, user: Uuid, rest: &str) -> Uuid {
    data(ask(&t.state, user, t.actor, rest).await)["generateImage"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// Draws a sheet with `key` and approves it.
async fn draw(t: &Table, user: Uuid, key: &str, subject: &str) {
    let job = asked(
        t,
        user,
        &format!(r#"subject: "{subject}", depictedAs: WOMAN"#),
    )
    .await;
    make(&t.state, key, job).await;
    accept::accept(&t.state, user, false, None, job, false)
        .await
        .expect("approved");
}

async fn put_portrait(t: &Table) {
    crate::graphql::mutations_actor_images::upload_actor_image_impl(
        &t.state,
        t.gm,
        false,
        t.actor,
        "portrait".into(),
        tiny_png_bytes(),
        None,
    )
    .await
    .expect("a portrait");
}

#[test]
fn a_drawn_sheet_is_the_characters_only_once_approved() {
    with(&on_with_references(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let before = sheet_of(&t, t.gm).await;
        assert_eq!(before["picture"], Value::Null);
        assert_eq!(before["subject"], Value::Null);
        assert_eq!(suggested(&t, t.gm).await, json!([]));

        let job = asked(&t, t.gm, r#"subject: " a tall woman ", depictedAs: WOMAN"#).await;
        make(&t.state, &key, job).await;
        // Finished, and still only a candidate (FR-004).
        assert_eq!(sheet_of(&t, t.gm).await["picture"], Value::Null);
        assert_eq!(suggested(&t, t.gm).await, json!([]));

        let accepted = accept::accept(&t.state, t.gm, false, None, job, false)
            .await
            .expect("approved");
        let after = sheet_of(&t, t.gm).await;
        assert_eq!(after["subject"], "a tall woman");
        assert_eq!(after["picture"]["version"], 1);
        assert_eq!(after["picture"]["versionId"], json!(accepted.asset_id));
        let offered = suggested(&t, t.gm).await;
        assert_eq!(offered[0]["kind"], "SHEET");
        assert_eq!(offered[0]["id"], json!(t.actor));
        assert_eq!(offered[0]["picture"]["versionId"], json!(accepted.asset_id));
    });
}

#[test]
fn a_new_sheet_replaces_the_old_for_later_pictures_only() {
    with(&on_with_references(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        draw(&t, t.gm, &key, "a tall woman").await;
        // A picture of the character, asked for with the first sheet.
        let call_hello = json!({ "version": "0.3.0", "capabilities": ["image_generation"],
            "modelLabel": "FLUX.2 [klein] 4B", "capacity": 2, "references": "supported" });
        let (status, body) =
            call(&t.state, "POST", "/local-ai/hello", Some(&key), call_hello).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let mut request = portrait(t.actor, "at dusk");
        request.drawing = Drawing {
            references: vec![(Kind::Sheet, t.actor)],
            ..Drawing::default()
        };
        let old = admit(&t.state, &person(t.gm), request).await.unwrap();
        make(&t.state, &key, old.id).await;
        accept::accept(&t.state, t.gm, false, None, old.id, false)
            .await
            .expect("used");
        let portrait_of = || async {
            sqlx::query_scalar!(
                "SELECT asset_id FROM world_actor_images WHERE actor_id = $1",
                t.actor
            )
            .fetch_all(&t.state.pg)
            .await
            .unwrap()
        };
        let made = portrait_of().await;
        assert_eq!(made.len(), 1);

        draw(&t, t.gm, &key, "a tall woman in silver plate").await;
        let now = sheet_of(&t, t.gm).await;
        assert_eq!(now["picture"]["version"], 2);
        assert_eq!(now["subject"], "a tall woman in silver plate");
        assert_eq!(portrait_of().await, made, "the finished picture stands");
        let used = sqlx::query_scalar!(
            "SELECT version FROM image_generation_references WHERE job_id = $1",
            old.id
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(used, Some(1), "and its record names the sheet it used");

        let removed = data(
            gql(
                &t.state,
                t.gm,
                &format!(
                    r#"mutation {{ removeActorReferenceSheet(actorId: "{}") }}"#,
                    t.actor
                ),
            )
            .await,
        );
        assert_eq!(removed["removeActorReferenceSheet"], true);
        let gone = sheet_of(&t, t.gm).await;
        assert_eq!(gone["picture"], Value::Null);
        assert_eq!(gone["subject"], "a tall woman in silver plate");
        assert_eq!(suggested(&t, t.gm).await, json!([]));
        assert_eq!(portrait_of().await, made);
    });
}

#[test]
fn a_sheet_can_start_from_the_portrait() {
    with(&on_with_references(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let rest = r#"subject: "a tall woman", depictedAs: WOMAN, fromPortrait: true"#;
        assert_eq!(sheet_of(&t, t.gm).await["hasPortrait"], false);
        assert!(!ask(&t.state, t.gm, t.actor, rest).await.errors.is_empty());

        put_portrait(&t).await;
        assert_eq!(sheet_of(&t, t.gm).await["hasPortrait"], true);
        // The generator has not said that it can.
        assert_eq!(
            refused(&ask(&t.state, t.gm, t.actor, rest).await),
            "GENERATOR_WITHOUT_REFERENCES"
        );
        let hello = json!({ "version": "0.3.0", "capabilities": ["image_generation"],
            "modelLabel": "FLUX.2 [klein] 4B", "capacity": 2, "references": "supported" });
        call(&t.state, "POST", "/local-ai/hello", Some(&key), hello).await;
        let job = asked(&t, t.gm, rest).await;
        make(&t.state, &key, job).await;
        accept::accept(&t.state, t.gm, false, None, job, false)
            .await
            .expect("approved");
        assert_eq!(sheet_of(&t, t.gm).await["picture"]["version"], 1);
    });
}

#[test]
fn the_words_start_from_what_is_already_written() {
    with(&on_with_references(), || async {
        let t = table();
        connected_key(&t.state, t.gm).await;
        sqlx::query!(
            "UPDATE world_actors SET description = 'A knight of the lake' WHERE id = $1",
            t.actor
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(
            sheet_of(&t, t.gm).await["suggestedWords"],
            "A knight of the lake"
        );
        admit(&t.state, &person(t.gm), portrait(t.actor, "Scarred, grey"))
            .await
            .unwrap();
        assert_eq!(sheet_of(&t, t.gm).await["suggestedWords"], "Scarred, grey");
        // Another person's request is not quoted to someone else.
        let co = {
            let mut db = test_db();
            let user = insert_test_user(&mut db);
            crate::test_support::pg::insert_test_world_member(&mut db, t.world, user, "Player");
            user
        };
        claim(&t.state, t.world, co, t.actor).await;
        assert_eq!(
            sheet_of(&t, co).await["suggestedWords"],
            "A knight of the lake"
        );
    });
}

#[test]
fn a_player_reaches_their_own_characters_sheet_and_no_other() {
    with(&on_with_references(), || async {
        let c = player_cast().await;
        let t = &c.t;
        let (_, key) = connected_key(&t.state, c.b).await;
        draw(t, c.b, &key, "a tall woman").await;
        assert_eq!(sheet_of(t, c.b).await["picture"]["version"], 1);

        // Another player: no reading, drawing, describing or removing, and
        // no word that there is a sheet.
        let (other, own) = member_with_character(&c, "Tamsin").await;
        connected_key(&t.state, other).await;
        assert_eq!(refused(&read(&t.state, other, t.actor).await), "FORBIDDEN");
        assert!(
            !ask(&t.state, other, t.actor, r#"subject: "x""#)
                .await
                .errors
                .is_empty()
        );
        for doc in [
            format!(
                r#"mutation {{ updateActorReferenceSheet(actorId: "{}", subject: "x") {{ subject }} }}"#,
                t.actor
            ),
            format!(
                r#"mutation {{ removeActorReferenceSheet(actorId: "{}") }}"#,
                t.actor
            ),
            format!(
                r#"mutation {{ requestActorSheetUpload(actorId: "{}", subject: "x") {{ url }} }}"#,
                t.actor
            ),
        ] {
            assert_eq!(refused(&gql(&t.state, other, &doc).await), "FORBIDDEN");
        }
        assert_eq!(suggested(t, other).await, json!([]));
        // An unknown character is refused in the same words.
        let theirs = read(&t.state, other, t.actor).await;
        let nobody = read(&t.state, other, Uuid::now_v7()).await;
        assert_eq!(theirs.errors[0].message, nobody.errors[0].message);
        // Their own is theirs.
        assert!(read(&t.state, other, own).await.errors.is_empty());
        assert_eq!(sheet_of(t, c.b).await["subject"], "a tall woman");
    });
}

#[test]
fn a_paused_world_changes_no_sheet() {
    with(&on_with_references(), || async {
        let t = table();
        connected_key(&t.state, t.gm).await;
        sqlx::query!(
            "INSERT INTO world_play_pauses
               (id, world_id, world_name, paused_by, paused_by_name, grounds, created_by,
                updated_by)
             VALUES ($1, $2, 'A World', $3, 'operator', 'Spec 129 test pause', $3, $3)",
            Uuid::now_v7(),
            t.world,
            t.gm
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let drawing = ask(&t.state, t.gm, t.actor, r#"subject: "a tall woman""#).await;
        assert_eq!(refused(&drawing), "WORLD_PLAY_PAUSED");
        for doc in [
            format!(
                r#"mutation {{ updateActorReferenceSheet(actorId: "{}", subject: "x") {{ subject }} }}"#,
                t.actor
            ),
            format!(
                r#"mutation {{ removeActorReferenceSheet(actorId: "{}") }}"#,
                t.actor
            ),
            format!(
                r#"mutation {{ requestActorSheetUpload(actorId: "{}", subject: "x") {{ url }} }}"#,
                t.actor
            ),
        ] {
            assert_eq!(
                refused(&gql(&t.state, t.gm, &doc).await),
                "WORLD_PLAY_PAUSED"
            );
        }
    });
}

#[test]
fn the_short_description_is_corrected_and_checked() {
    with(&on_with_references(), || async {
        let t = table();
        let doc = |subject: &str| {
            format!(
                r#"mutation {{ updateActorReferenceSheet(actorId: "{}", subject: "{subject}") {{
                     {SHEET} }} }}"#,
                t.actor
            )
        };
        let changed = data(gql(&t.state, t.gm, &doc("  a tall woman ")).await);
        assert_eq!(
            changed["updateActorReferenceSheet"]["subject"],
            "a tall woman"
        );
        for bad in ["  ".to_owned(), "x".repeat(121)] {
            assert_eq!(refused(&gql(&t.state, t.gm, &doc(&bad)).await), "BAD_INPUT");
        }
        assert_eq!(sheet_of(&t, t.gm).await["subject"], "a tall woman");
    });
}

#[test]
fn the_sheet_is_behind_the_switch() {
    with(&on(), || async {
        let t = table();
        assert_eq!(refused(&read(&t.state, t.gm, t.actor).await), "FEATURE_OFF");
        assert_eq!(suggested(&t, t.gm).await, json!([]));
    });
}
