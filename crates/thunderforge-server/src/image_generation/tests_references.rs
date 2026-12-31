//! Spec 129: a generator says whether it paints from reference pictures; a
//! job that carries some reaches no other kind, and runs only while its
//! asker may still use every one of them. A child of `tests`, for its
//! helpers.

use super::super::admission;
use super::super::graphql::{LocalAiKey, status};
use super::super::reference_support::ReferenceCapability;
use super::*;
use crate::picture_references::ask::Drawing;
use crate::picture_references::store::{self, Owner};
use crate::picture_references::uses::Kind;
use crate::sharing::tests::{Cast, cast, shared_with};
use crate::test_support::tiny_png_bytes;

pub(super) fn on_with_references() -> Vec<(&'static str, Option<&'static str>)> {
    let mut vars = on();
    vars.retain(|(k, _)| *k != "THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER");
    vars.push(("THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER", Some("4")));
    vars.push(("THUNDERFORGE_FEATURE_PICTURE_REFERENCES", Some("true")));
    vars
}

pub(super) fn sharing_too() -> Vec<(&'static str, Option<&'static str>)> {
    let mut vars = on_with_references();
    vars.push(("THUNDERFORGE_FEATURE_CONNECTION_SHARING", Some("true")));
    vars
}

pub(super) async fn key_named(state: &AppState, user: Uuid, name: &str) -> (Uuid, String) {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (row, secret) = worker_keys::create(&mut conn, user, name)
        .await
        .unwrap()
        .unwrap();
    (row.id, secret)
}

/// The worker's hello, saying `references` about itself (or nothing).
pub(super) async fn hello(state: &AppState, key: &str, references: Option<&str>) {
    let mut body = json!({
        "version": "0.3.0", "capabilities": ["image_generation"],
        "modelLabel": "FLUX.2 [klein] 4B", "capacity": 2
    });
    if let Some(word) = references {
        body["references"] = json!(word);
    }
    let (status, body) = call(state, "POST", "/local-ai/hello", Some(key), body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn key_of(state: &AppState, user: Uuid, id: Uuid) -> LocalAiKey {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let row = worker_keys::list(&mut conn, user)
        .await
        .unwrap()
        .into_iter()
        .find(|k| k.id == id)
        .expect("the key");
    LocalAiKey::from_row(row, None)
}

/// The next job for `key`, or none after one empty claim. `claim` waits for
/// up to 25 s, so an empty one is cut short.
pub(super) async fn next(state: &AppState, key: &str) -> Option<Value> {
    let claim = call(state, "POST", "/local-ai/claim", Some(key), json!({}));
    match tokio::time::timeout(std::time::Duration::from_secs(3), claim).await {
        Ok((StatusCode::OK, body)) => Some(body["job"].clone()),
        Ok((StatusCode::NO_CONTENT, _)) | Err(_) => None,
        Ok((other, body)) => panic!("claim answered {other}: {body}"),
    }
}

pub(super) async fn sheet(state: &AppState, actor_id: Uuid, by: Uuid) {
    let owner = Owner::Sheet {
        actor_id,
        subject: "a tall woman".into(),
        depicted: None,
    };
    store::approve(state, &owner, None, tiny_png_bytes(), by)
        .await
        .expect("a sheet");
}

pub(super) fn from_sheet(actor: Uuid, prompt: &str) -> Request {
    Request {
        drawing: Drawing {
            references: vec![(Kind::Sheet, actor)],
            ..Drawing::default()
        },
        ..portrait(actor, prompt)
    }
}

pub(super) async fn row(state: &AppState, id: Uuid) -> jobs::JobRow {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    jobs::load(&mut conn, id).await.unwrap().unwrap()
}

/// A player of the table who may set the art of its character.
pub(super) async fn editor(t: &Table) -> Uuid {
    let user = {
        let mut db = crate::test_support::pg::test_db();
        let user = crate::test_support::pg::insert_test_user(&mut db);
        crate::test_support::pg::insert_test_world_member(&mut db, t.world, user, "Player");
        user
    };
    sqlx::query!(
        "INSERT INTO world_actor_permissions (id, actor_id, user_id, level)
         VALUES ($1, $2, $3, 'Editor')",
        Uuid::now_v7(),
        t.actor,
        user
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    user
}

async fn no_longer_an_editor(t: &Table, user: Uuid) {
    sqlx::query!(
        "DELETE FROM world_actor_permissions WHERE actor_id = $1 AND user_id = $2",
        t.actor,
        user
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
}

// ── T026: yes, no and silence ──────────────────────────────────────────

#[test]
fn a_key_shows_what_its_worker_last_said_about_references() {
    with(&on_with_references(), || async {
        let t = table();
        let (id, secret) = key_named(&t.state, t.gm, "desktop").await;
        assert_eq!(key_of(&t.state, t.gm, id).await.references, None);
        for (said, shown) in [
            (Some("supported"), ReferenceCapability::Supported),
            (Some("unsupported"), ReferenceCapability::Unsupported),
            (Some("sometimes"), ReferenceCapability::Unknown),
            (Some("supported"), ReferenceCapability::Supported),
            (None, ReferenceCapability::Unknown),
        ] {
            hello(&t.state, &secret, said).await;
            assert_eq!(key_of(&t.state, t.gm, id).await.references, Some(shown));
        }
    });
}

#[test]
fn the_status_says_whether_any_connected_generator_can() {
    with(&on_with_references(), || async {
        let t = table();
        assert_eq!(status(&t.state, t.gm).await.unwrap().references, None);
        for (name, said, shown) in [
            ("no", Some("unsupported"), ReferenceCapability::Unsupported),
            ("old", None, ReferenceCapability::Unknown),
            ("yes", Some("supported"), ReferenceCapability::Supported),
        ] {
            let (_, secret) = key_named(&t.state, t.gm, name).await;
            hello(&t.state, &secret, said).await;
            let status = status(&t.state, t.gm).await.unwrap();
            assert_eq!(status.references, Some(shown));
        }
    });
}

#[test]
fn a_share_says_it_too_and_where_the_pictures_go() {
    with(&sharing_too(), || async {
        let c = cast().await;
        shared_with(&c, "AT_ONCE", None, "WHAT_THEY_MAY_CHANGE", true).await;
        for (said, shown) in [
            (Some("supported"), "SUPPORTED"),
            (Some("unsupported"), "UNSUPPORTED"),
            (None, "UNKNOWN"),
        ] {
            hello(&c.t.state, &c.ka_secret, said).await;
            let share = share_seen_by(&c, c.b).await;
            assert_eq!(share["references"], json!(shown));
            let notice = share["referencesNotice"].as_str().expect("a notice");
            assert!(notice.contains("machine"), "{notice}");
            // Your own generator is your own machine.
            let own = share_seen_by(&c, c.sharer).await;
            assert_eq!(own["referencesNotice"], Value::Null);
        }
    });
}

async fn share_seen_by(c: &Cast, who: Uuid) -> Value {
    let doc = format!(
        r#"{{ worldConnectionShares(worldId: "{}") {{ shares {{ references referencesNotice }} }} }}"#,
        c.t.world
    );
    let out = crate::sharing::tests::data(crate::sharing::tests::gql(&c.t.state, who, &doc).await);
    out["worldConnectionShares"]["shares"][0].clone()
}

// ── T027: only a generator that can (FR-013, SC-005) ───────────────────

#[test]
fn asking_with_references_needs_a_generator_that_said_it_can() {
    with(&on_with_references(), || async {
        let t = table();
        sheet(&t.state, t.actor, t.gm).await;
        let (_, secret) = key_named(&t.state, t.gm, "desktop").await;
        for said in [None, Some("unsupported")] {
            hello(&t.state, &secret, said).await;
            let refused = admit(&t.state, &person(t.gm), from_sheet(t.actor, "at dusk"))
                .await
                .unwrap_err();
            assert_eq!(code(&refused), "GENERATOR_WITHOUT_REFERENCES");
        }
        let stored = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM image_generation_jobs WHERE requested_by = $1"#,
            t.gm
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(stored, 0, "a refusal stores nothing");

        // Without them it goes ahead, as offered.
        admit(&t.state, &person(t.gm), portrait(t.actor, "at dusk"))
            .await
            .expect("admitted");
        hello(&t.state, &secret, Some("supported")).await;
        admit(&t.state, &person(t.gm), from_sheet(t.actor, "at dusk"))
            .await
            .expect("admitted");
    });
}

#[test]
fn a_job_with_references_never_reaches_a_generator_that_cannot() {
    with(&on_with_references(), || async {
        let t = table();
        sheet(&t.state, t.actor, t.gm).await;
        let (_, can) = key_named(&t.state, t.gm, "can").await;
        let (_, cannot) = key_named(&t.state, t.gm, "cannot").await;
        let (_, silent) = key_named(&t.state, t.gm, "silent").await;
        hello(&t.state, &can, Some("supported")).await;
        hello(&t.state, &cannot, Some("unsupported")).await;
        hello(&t.state, &silent, None).await;
        let job = admit(&t.state, &person(t.gm), from_sheet(t.actor, "at dusk"))
            .await
            .unwrap();
        assert_eq!(next(&t.state, &cannot).await, None);
        assert_eq!(next(&t.state, &silent).await, None);
        // One that could, and now says it cannot, is no exception.
        hello(&t.state, &can, Some("unsupported")).await;
        assert_eq!(next(&t.state, &can).await, None);
        assert_eq!(row(&t.state, job.id).await.state, jobs::WAITING);

        hello(&t.state, &can, Some("supported")).await;
        let claimed = next(&t.state, &can).await.expect("the job");
        assert_eq!(claimed["id"], json!(job.id));
        assert_eq!(
            claimed["references"],
            json!([{
                "position": 1,
                "path": format!("/api/local-ai/jobs/{}/references/1", job.id)
            }])
        );
        let painted = claimed["prompt"].as_str().unwrap();
        assert!(painted.contains("image 1"), "{painted}");
        assert!(painted.contains("at dusk"), "{painted}");
        // The person's own words stay theirs.
        assert_eq!(row(&t.state, job.id).await.prompt, "at dusk");
    });
}

#[test]
fn a_shared_generator_must_have_said_it_can() {
    with(&sharing_too(), || async {
        let c = cast().await;
        let share = shared_with(&c, "AT_ONCE", None, "WHAT_THEY_MAY_CHANGE", true).await;
        sheet(&c.t.state, c.t.actor, c.t.gm).await;
        let asker = person(c.b);
        let ask = || {
            admission::admit_through(
                &c.t.state,
                &asker,
                from_sheet(c.t.actor, "at dusk"),
                Some(share),
            )
        };
        for said in [None, Some("unsupported")] {
            hello(&c.t.state, &c.ka_secret, said).await;
            assert_eq!(
                code(&ask().await.unwrap_err()),
                "GENERATOR_WITHOUT_REFERENCES"
            );
        }
        hello(&c.t.state, &c.ka_secret, Some("supported")).await;
        let job = ask().await.expect("admitted");
        let claimed = next(&c.t.state, &c.ka_secret).await.expect("the job");
        assert_eq!(claimed["id"], json!(job.id));
        assert_eq!(claimed["references"].as_array().map(Vec::len), Some(1));
    });
}

#[test]
fn references_are_refused_while_the_switch_is_off() {
    with(&on(), || async {
        let t = table();
        sheet(&t.state, t.actor, t.gm).await;
        let (_, secret) = key_named(&t.state, t.gm, "desktop").await;
        hello(&t.state, &secret, Some("supported")).await;
        let refused = admit(&t.state, &person(t.gm), from_sheet(t.actor, "at dusk"))
            .await
            .unwrap_err();
        assert_eq!(code(&refused), "FEATURE_OFF");
    });
}

// ── T028: the rights of now (FR-022) ───────────────────────────────────

#[test]
fn a_right_lost_before_the_claim_fails_the_job_and_the_next_is_offered() {
    with(&on_with_references(), || async {
        let t = table();
        let player = editor(&t).await;
        sheet(&t.state, t.actor, t.gm).await;
        let (_, secret) = key_named(&t.state, player, "desktop").await;
        hello(&t.state, &secret, Some("supported")).await;
        let lost = admit(&t.state, &person(player), from_sheet(t.actor, "at dusk"))
            .await
            .unwrap();
        let plain = admit(&t.state, &person(player), portrait(t.actor, "at dawn"))
            .await
            .unwrap();
        no_longer_an_editor(&t, player).await;
        let claimed = next(&t.state, &secret).await.expect("the next job");
        assert_eq!(claimed["id"], json!(plain.id));
        assert!(claimed.get("references").is_none(), "{claimed}");
        let ended = row(&t.state, lost.id).await;
        assert_eq!(ended.state, jobs::FAILED);
        assert_eq!(ended.reason_code.as_deref(), Some("reference_unavailable"));
        // It does not say which character.
        let label = label_of(&t).await;
        assert!(!ended.reason_message.unwrap().contains(&label));
    });
}

#[test]
fn a_sheet_removed_before_the_claim_is_named_to_who_may_change_it() {
    with(&on_with_references(), || async {
        let t = table();
        sheet(&t.state, t.actor, t.gm).await;
        let (_, secret) = key_named(&t.state, t.gm, "desktop").await;
        hello(&t.state, &secret, Some("supported")).await;
        let job = admit(&t.state, &person(t.gm), from_sheet(t.actor, "at dusk"))
            .await
            .unwrap();
        store::remove_sheet(&t.state, t.actor, t.gm).await.unwrap();
        assert_eq!(next(&t.state, &secret).await, None);
        let ended = row(&t.state, job.id).await;
        assert_eq!(ended.state, jobs::FAILED);
        assert!(ended.reason_message.unwrap().contains(&label_of(&t).await));
    });
}

#[test]
fn a_finished_picture_is_not_used_once_its_reference_is_gone() {
    with(&on_with_references(), || async {
        let t = table();
        sheet(&t.state, t.actor, t.gm).await;
        let (_, secret) = key_named(&t.state, t.gm, "desktop").await;
        hello(&t.state, &secret, Some("supported")).await;
        let job = admit(&t.state, &person(t.gm), from_sheet(t.actor, "at dusk"))
            .await
            .unwrap();
        let claimed = next(&t.state, &secret).await.expect("the job");
        let url = claimed["upload"]["url"].as_str().unwrap();
        let (status, body) = put_picture(&t.state, url, "image/png", tiny_png_bytes()).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        store::remove_sheet(&t.state, t.actor, t.gm).await.unwrap();
        let refused = accept::accept(&t.state, t.gm, false, None, job.id, false)
            .await
            .unwrap_err();
        assert_eq!(code(&refused), "REFERENCE_NOT_AVAILABLE");
        let ended = row(&t.state, job.id).await;
        assert_eq!(ended.state, jobs::FAILED);
        assert_eq!(ended.reason_code.as_deref(), Some("reference_unavailable"));
        assert_eq!(ended.candidate_key, None);
        let images = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM world_actor_images WHERE actor_id = $1"#,
            t.actor
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(images, 0, "nothing on the character changed");
    });
}

// ── T029: the worker's copy of each picture (FR-024) ───────────────────

/// The answer to a key asking for one reference: status, type, cache, bytes.
async fn fetch(state: &AppState, path: &str, key: &str) -> (StatusCode, String, String, Vec<u8>) {
    let response = super::super::worker_routes::router()
        .with_state(state.clone())
        .oneshot(
            HttpRequest::builder()
                .uri(path.strip_prefix("/api").unwrap_or(path))
                .header(header::AUTHORIZATION, format!("Bearer {key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let named = |name| {
        response
            .headers()
            .get(name)
            .map(|v| v.to_str().unwrap().to_owned())
            .unwrap_or_default()
    };
    let (kind, cache) = (named(header::CONTENT_TYPE), named(header::CACHE_CONTROL));
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, kind, cache, bytes.to_vec())
}

#[test]
fn a_worker_reads_the_references_of_the_job_it_holds_and_no_others() {
    with(&on_with_references(), || async {
        let t = table();
        sheet(&t.state, t.actor, t.gm).await;
        let (_, secret) = key_named(&t.state, t.gm, "desktop").await;
        let (_, other) = key_named(&t.state, t.gm, "laptop").await;
        hello(&t.state, &secret, Some("supported")).await;
        let job = admit(&t.state, &person(t.gm), from_sheet(t.actor, "at dusk"))
            .await
            .unwrap();
        let at = |n: &str| format!("/api/local-ai/jobs/{}/references/{n}", job.id);
        let unknown = fetch(
            &t.state,
            &format!("/api/local-ai/jobs/{}/references/1", Uuid::now_v7()),
            &secret,
        )
        .await;
        assert_eq!(unknown.0, StatusCode::NOT_FOUND);

        // Waiting: nobody holds it yet.
        assert_eq!(fetch(&t.state, &at("1"), &secret).await, unknown);

        next(&t.state, &secret).await.expect("the job");
        let (status, kind, cache, bytes) = fetch(&t.state, &at("1"), &secret).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(kind, "image/png");
        assert_eq!(cache, "no-store");
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::Png
        );

        // Another key of the same person, and places it does not have.
        assert_eq!(fetch(&t.state, &at("1"), &other).await, unknown);
        for n in ["0", "2", "-1", "99999", "one"] {
            assert_eq!(fetch(&t.state, &at(n), &secret).await, unknown, "{n}");
        }

        // Replaced: this job still has the one it was asked for with.
        sheet(&t.state, t.actor, t.gm).await;
        assert_eq!(fetch(&t.state, &at("1"), &secret).await.0, StatusCode::OK);

        // The job over, whatever became of it.
        sqlx::query!(
            "UPDATE image_generation_jobs SET state = 'failed' WHERE id = $1",
            job.id
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(fetch(&t.state, &at("1"), &secret).await, unknown);
    });
}

#[test]
fn a_removed_or_taken_down_reference_is_no_longer_read() {
    with(&on_with_references(), || async {
        for taken_down in [false, true] {
            let t = table();
            sheet(&t.state, t.actor, t.gm).await;
            let (_, secret) = key_named(&t.state, t.gm, "desktop").await;
            hello(&t.state, &secret, Some("supported")).await;
            let job = admit(&t.state, &person(t.gm), from_sheet(t.actor, "at dusk"))
                .await
                .unwrap();
            next(&t.state, &secret).await.expect("the job");
            let path = format!("/api/local-ai/jobs/{}/references/1", job.id);
            assert_eq!(fetch(&t.state, &path, &secret).await.0, StatusCode::OK);
            if taken_down {
                crate::picture_references::tests::take_down(
                    &t.state,
                    t.world,
                    t.gm,
                    job_version(&t, job.id).await,
                )
                .await;
            } else {
                store::remove_sheet(&t.state, t.actor, t.gm).await.unwrap();
            }
            let (status, _, _, body) = fetch(&t.state, &path, &secret).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["code"], json!("JOB_UNKNOWN"));
        }
    });
}

async fn job_version(t: &Table, job: Uuid) -> Uuid {
    sqlx::query_scalar!(
        "SELECT version_id FROM image_generation_references WHERE job_id = $1",
        job
    )
    .fetch_one(&t.state.pg)
    .await
    .unwrap()
    .expect("a version")
}

async fn label_of(t: &Table) -> String {
    sqlx::query_scalar!("SELECT label FROM world_actors WHERE id = $1", t.actor)
        .fetch_one(&t.state.pg)
        .await
        .unwrap()
}
