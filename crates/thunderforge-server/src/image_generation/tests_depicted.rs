//! Spec 131: a character's sheet says whether it is a woman, a man or
//! something else, and so do the words of the sheet and of every later
//! picture. A child of `tests`, for its helpers.

use super::references::{hello, next, on_with_references};
use super::*;
use crate::sharing::tests::{data, gql, member_with_character, player_cast};
use crate::test_support::tiny_png_bytes;

const RED: &str = "a tall big haired red head";

/// `generateImage` through GraphQL, as the dialog and an assistant send it.
async fn generate(t: &Table, user: Uuid, input: &str) -> async_graphql::Response {
    let doc = format!("mutation {{ generateImage(input: {{ {input} }}) {{ id notice }} }}");
    gql(&t.state, user, &doc).await
}

async fn draw_sheet(t: &Table, rest: &str) -> async_graphql::Response {
    let input = format!(
        r#"target: {{ kind: ACTOR_SHEET, id: "{}" }}, {rest}"#,
        t.actor
    );
    generate(t, t.gm, &input).await
}

async fn token(t: &Table, words: &str, actors: &[Uuid]) -> async_graphql::Response {
    let references: Vec<_> = actors
        .iter()
        .map(|a| format!(r#"{{ kind: SHEET, id: "{a}" }}"#))
        .collect();
    let input = format!(
        r#"target: {{ kind: ACTOR, id: "{}", role: "token" }}, prompt: "{words}",
           references: [{}]"#,
        t.actor,
        references.join(", ")
    );
    generate(t, t.gm, &input).await
}

/// The words the generator is handed for its next job.
async fn painted(t: &Table, key: &str) -> String {
    let job = next(&t.state, key).await.expect("a job");
    job["prompt"].as_str().unwrap().to_owned()
}

/// Makes and approves what was just asked for; the words it was made from.
async fn finish(t: &Table, key: &str, asked: async_graphql::Response) -> String {
    let id: Uuid = data(asked)["generateImage"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let words = sqlx::query_scalar!(
        "SELECT painted_prompt FROM image_generation_jobs WHERE id = $1",
        id
    )
    .fetch_one(&t.state.pg)
    .await
    .unwrap();
    crate::sharing::tests::make(&t.state, key, id).await;
    accept::accept(&t.state, t.gm, false, None, id, false)
        .await
        .expect("approved");
    words.expect("a sheet has painted words")
}

async fn sheet(t: &Table) -> Value {
    let doc = format!(
        r#"{{ actorReferenceSheet(actorId: "{}") {{
             subject depictedAs depictedWords notice picture {{ versionId version }} }} }}"#,
        t.actor
    );
    data(gql(&t.state, t.gm, &doc).await)["actorReferenceSheet"].clone()
}

async fn update(t: &Table, user: Uuid, rest: &str) -> async_graphql::Response {
    let doc = format!(
        r#"mutation {{ updateActorReferenceSheet(actorId: "{}", {rest}) {{ notice }} }}"#,
        t.actor
    );
    gql(&t.state, user, &doc).await
}

async fn jobs_of(t: &Table) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM image_generation_jobs WHERE world_id = $1"#,
        t.world
    )
    .fetch_one(&t.state.pg)
    .await
    .unwrap()
}

async fn ready(t: &Table) -> String {
    let (_, key) = connected_key(&t.state, t.gm).await;
    hello(&t.state, &key, Some("supported")).await;
    key
}

#[test]
fn a_sheet_waits_for_the_answer() {
    with(&on_with_references(), || async {
        let t = table();
        ready(&t).await;
        for (rest, refusal) in [
            (r#"subject: "a tall red head""#, "DEPICTED_AS_REQUIRED"),
            (
                r#"subject: "a tall red head", depictedWords: "a construct""#,
                "BAD_INPUT",
            ),
            (
                r#"subject: "a tall red head", depictedAs: MAN, depictedWords: "a construct""#,
                "BAD_INPUT",
            ),
            (
                r#"subject: "x", depictedAs: SOMETHING_ELSE, depictedWords: "a forbidden thing""#,
                "PROMPT_REFUSED",
            ),
        ] {
            assert_eq!(refused(&draw_sheet(&t, rest).await), refusal, "{rest}");
        }
        let long = format!(
            r#"subject: "x", depictedAs: SOMETHING_ELSE, depictedWords: "{}""#,
            "x".repeat(61)
        );
        assert_eq!(refused(&draw_sheet(&t, &long).await), "BAD_INPUT");
        // Only a sheet has an answer.
        let other = format!(
            r#"target: {{ kind: ACTOR, id: "{}", role: "token" }}, prompt: "x", depictedAs: MAN"#,
            t.actor
        );
        assert_eq!(refused(&generate(&t, t.gm, &other).await), "BAD_INPUT");
        assert_eq!(jobs_of(&t).await, 0, "nothing was queued");
        // The refusal tells an assistant what to ask, and not to guess.
        let said = draw_sheet(&t, r#"subject: "a tall red head""#).await;
        let said = &said.errors[0].message;
        for part in ["WOMAN", "MAN", "SOMETHING_ELSE", "Ask the person"] {
            assert!(said.contains(part), "{said}");
        }
    });
}

#[test]
fn the_sheet_and_every_later_picture_say_it() {
    with(&on_with_references(), || async {
        let t = table();
        let key = ready(&t).await;
        // No clothes or pose either: a sheet needs none.
        let rest = format!(r#"subject: "{RED}", depictedAs: WOMAN"#);
        let words = finish(&t, &key, draw_sheet(&t, &rest).await).await;
        assert!(
            words.contains("of one woman, a tall big haired red head"),
            "{words}"
        );
        let now = sheet(&t).await;
        assert_eq!(now["subject"], RED, "the description stays the person's");
        assert_eq!(now["depictedAs"], "WOMAN");
        assert_eq!(now["picture"]["version"], 1);
        let stored = sqlx::query_scalar!(
            "SELECT words FROM picture_reference_versions WHERE actor_id = $1",
            t.actor
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(stored, None, "no words were asked for");

        assert!(token(&t, "at dusk", &[t.actor]).await.errors.is_empty());
        let later = painted(&t, &key).await;
        assert!(
            later.contains("woman, a tall big haired red head"),
            "{later}"
        );
        // Anything but a sheet still needs words.
        assert_eq!(refused(&token(&t, " ", &[t.actor]).await), "PROMPT_INVALID");
    });
}

#[test]
fn a_sheet_from_the_portrait_says_it_too() {
    with(&on_with_references(), || async {
        let t = table();
        let key = ready(&t).await;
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
        let rest = r#"subject: "a tall red head", fromPortrait: true,
            depictedAs: SOMETHING_ELSE, depictedWords: "a brass construct""#;
        assert!(draw_sheet(&t, rest).await.errors.is_empty());
        let words = painted(&t, &key).await;
        assert!(
            words.contains("brass construct, a tall red head from image 1"),
            "{words}"
        );
    });
}

#[test]
fn an_old_sheet_is_answered_without_a_new_picture() {
    with(&on_with_references(), || async {
        let t = table();
        let key = ready(&t).await;
        // As one from before the question: no answer.
        super::references::sheet(&t.state, t.actor, t.gm).await;
        let set = async |rest: &str| data(update(&t, t.gm, rest).await);
        set(r#"subject: "a tall red head""#).await;
        let before = sheet(&t).await;
        assert_eq!(before["depictedAs"], Value::Null);

        set(r#"subject: "a tall red head", depictedAs: WOMAN"#).await;
        let after = sheet(&t).await;
        assert_eq!(after["depictedAs"], "WOMAN");
        assert_eq!(after["picture"], before["picture"], "the same version");
        assert!(token(&t, "at dusk", &[t.actor]).await.errors.is_empty());
        let words = painted(&t, &key).await;
        assert!(words.contains("woman, a tall red head"), "{words}");

        // Left out, it stays, and so do the person's own words.
        let own = r#"subject: "x", depictedAs: SOMETHING_ELSE, depictedWords: "a construct""#;
        set(own).await;
        set(r#"subject: "a tall red head""#).await;
        let kept = sheet(&t).await;
        assert_eq!(kept["depictedAs"], "SOMETHING_ELSE");
        assert_eq!(kept["depictedWords"], "a construct");
        // Another answer takes the words with it.
        set(r#"subject: "a tall red head", depictedAs: MAN"#).await;
        assert_eq!(sheet(&t).await["depictedWords"], Value::Null);
        // A new picture that says nothing about it keeps the answer.
        super::references::sheet(&t.state, t.actor, t.gm).await;
        assert_eq!(sheet(&t).await["depictedAs"], "MAN");
    });
}

#[test]
fn a_disagreement_is_said_and_stops_nothing() {
    with(&on_with_references(), || async {
        let t = table();
        ready(&t).await;
        let rest = r#"subject: "a tall woman", depictedAs: MAN"#;
        let drawn = data(draw_sheet(&t, rest).await);
        let said = drawn["generateImage"]["notice"].as_str().unwrap();
        assert!(said.contains("follow the answer"), "{said}");
        let changed = data(update(&t, t.gm, rest).await);
        assert!(changed["updateActorReferenceSheet"]["notice"].is_string());
        let upload = format!(
            r#"mutation {{ requestActorSheetUpload(actorId: "{}", {rest}) {{ notice }} }}"#,
            t.actor
        );
        let response = gql(&t.state, t.gm, &upload).await;
        assert!(data(response)["requestActorSheetUpload"]["notice"].is_string());

        let agrees = r#"subject: "a tall woman", depictedAs: WOMAN"#;
        let changed = data(update(&t, t.gm, agrees).await);
        assert_eq!(changed["updateActorReferenceSheet"]["notice"], Value::Null);
    });
}

#[test]
fn each_character_in_a_picture_has_its_own_answer() {
    with(&on_with_references(), || async {
        let c = player_cast().await;
        let t = &c.t;
        let key = ready(t).await;
        let (_, other) = member_with_character(&c, "Tamsin").await;
        for (actor, rest) in [
            (t.actor, r#"subject: "a tall red head", depictedAs: WOMAN"#),
            (other, r#"subject: "a stout smith", depictedAs: MAN"#),
        ] {
            super::references::sheet(&t.state, actor, t.gm).await;
            let doc = format!(
                r#"mutation {{ updateActorReferenceSheet(actorId: "{actor}", {rest}) {{ subject }} }}"#
            );
            data(gql(&t.state, t.gm, &doc).await);
        }
        let asked = token(t, "They argue", &[t.actor, other]).await;
        assert!(asked.errors.is_empty(), "{:?}", asked.errors);
        let words = painted(t, &key).await;
        for part in ["woman, a tall red head", "man, a stout smith"] {
            assert!(words.contains(part), "{part}: {words}");
        }
    });
}

#[test]
fn another_player_learns_and_changes_nothing() {
    with(&on_with_references(), || async {
        let c = player_cast().await;
        let t = &c.t;
        let (other, _) = member_with_character(&c, "Tamsin").await;
        // Told of the missing right, not of the missing answer.
        let ask = format!(
            r#"target: {{ kind: ACTOR_SHEET, id: "{}" }}, subject: "x""#,
            t.actor
        );
        assert_ne!(
            refused(&generate(t, other, &ask).await),
            "DEPICTED_AS_REQUIRED"
        );
        let doc = format!(
            r#"{{ actorReferenceSheet(actorId: "{}") {{ depictedAs depictedWords }} }}"#,
            t.actor
        );
        assert_eq!(refused(&gql(&t.state, other, &doc).await), "FORBIDDEN");
        let rest = r#"subject: "x", depictedAs: MAN"#;
        assert_eq!(refused(&update(t, other, rest).await), "FORBIDDEN");
    });
}

#[test]
fn a_job_from_before_the_question_still_finishes() {
    with(&on_with_references(), || async {
        let t = table();
        let key = ready(&t).await;
        let asked = draw_sheet(&t, r#"subject: "a tall red head", depictedAs: WOMAN"#).await;
        sqlx::query!(
            "UPDATE image_generation_jobs SET depicted_as = NULL WHERE world_id = $1",
            t.world
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        finish(&t, &key, asked).await;
        let now = sheet(&t).await;
        assert_eq!(now["picture"]["version"], 1);
        assert_eq!(now["depictedAs"], Value::Null, "nothing is made up");
    });
}
