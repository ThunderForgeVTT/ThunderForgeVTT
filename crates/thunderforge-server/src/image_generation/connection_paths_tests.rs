//! Spec 124 US2 and US4 (T014–T020, T030): a person's local AI suite and
//! its jobs answer to no one else. Every probe of someone else's job gets,
//! word for word, what a random id gets, and the owner's job is unchanged.
//! A child of `tests`, for its helpers.

use futures_util::StreamExt as _;

use super::super::graphql::job_updates;
use super::mcp::{SCOPES, connect, tool};
use super::*;
use crate::mcp::grant::Perspective;
use crate::test_support::pg::insert_test_world_member;

fn someone(user_id: Uuid) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "Player".into(),
        disabled: false,
    }
}

async fn gql(state: &AppState, user: Uuid, query: &str) -> async_graphql::Response {
    async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state.clone())
    .data(super::super::provenance::loader(state.clone()))
    .finish()
    .execute(async_graphql::Request::new(query).data(someone(user)))
    .await
}

/// What a refusal says, with `id` written as `<id>`: the words and the code.
fn answer(response: &async_graphql::Response, id: Uuid) -> (String, String) {
    let e = response.errors.first().expect("refused");
    let code = e
        .extensions
        .as_ref()
        .and_then(|x| x.get("code"))
        .map(|v| v.to_string())
        .unwrap_or_default();
    (e.message.replace(&id.to_string(), "<id>"), code)
}

/// A finished candidate of `user`'s, made through the worker routes.
async fn finished(state: &AppState, user: Uuid, key: &str, actor: Uuid) -> jobs::JobRow {
    let job = admit(state, &person(user), portrait(actor, "theirs"))
        .await
        .unwrap();
    let (_, body) = call(state, "POST", "/local-ai/claim", Some(key), json!({})).await;
    assert_eq!(body["job"]["id"], json!(job.id), "{body}");
    let url = body["job"]["upload"]["url"].as_str().unwrap().to_owned();
    let (status, body) = put_picture(state, &url, "image/png", tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    load(state, job.id).await
}

async fn load(state: &AppState, id: Uuid) -> jobs::JobRow {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    jobs::load(&mut conn, id).await.unwrap().unwrap()
}

async fn refusals(state: &AppState, user: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM connection_refusals WHERE user_id = $1"#,
        user
    )
    .fetch_one(&state.pg)
    .await
    .unwrap()
}

/// A's world with a character, and B a member of it.
struct Two {
    t: Table,
    b: Uuid,
}

fn two(b_role: &str) -> Two {
    let t = table();
    let mut db = test_db();
    let b = insert_test_user(&mut db);
    insert_test_world_member(&mut db, t.world, b, b_role);
    Two { t, b }
}

/// The probes a stranger may send for a job, as GraphQL documents.
fn probes(id: Uuid) -> Vec<(&'static str, String)> {
    vec![
        (
            "imageGenerationJob",
            format!(r#"{{ imageGenerationJob(id: "{id}") {{ id state }} }}"#),
        ),
        (
            "cancelImageGeneration",
            format!(r#"mutation {{ cancelImageGeneration(jobId: "{id}") {{ id }} }}"#),
        ),
        (
            "discardGeneratedImage",
            format!(r#"mutation {{ discardGeneratedImage(jobId: "{id}") {{ id }} }}"#),
        ),
        (
            "acceptGeneratedImage",
            format!(r#"mutation {{ acceptGeneratedImage(jobId: "{id}") {{ assetId }} }}"#),
        ),
        (
            "imageCandidateLink",
            format!(r#"mutation {{ imageCandidateLink(jobId: "{id}") {{ url }} }}"#),
        ),
    ]
}

// ── T014: GraphQL, as a stranger in the same world ─────────────────────

#[test]
fn a_strangers_graphql_probe_reads_as_a_random_id_and_changes_nothing() {
    with(&on(), || async {
        let Two { t, b } = two("Player");
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = finished(&t.state, t.gm, &key, t.actor).await;
        let random = Uuid::now_v7();
        let before = refusals(&t.state, b).await;
        for ((name, theirs), (_, nothing)) in probes(job.id).into_iter().zip(probes(random)) {
            let theirs = gql(&t.state, b, &theirs).await;
            let nothing = gql(&t.state, b, &nothing).await;
            assert_eq!(
                answer(&theirs, job.id),
                answer(&nothing, random),
                "{name}: another person's job must read as no job"
            );
        }
        // The subscription's first answer, too.
        let theirs = Box::pin(job_updates(t.state.clone(), b, job.id))
            .next()
            .await
            .unwrap();
        let nothing = Box::pin(job_updates(t.state.clone(), b, random))
            .next()
            .await
            .unwrap();
        assert_eq!(
            theirs.unwrap_err().message,
            nothing.unwrap_err().message,
            "imageGenerationJobUpdated"
        );
        // A's job is as it was, and A can still use it.
        let after = load(&t.state, job.id).await;
        assert_eq!(after.state, jobs::FINISHED);
        assert!(after.candidate_key.is_some());
        // Every probe, A's id or a random one, is on the record.
        assert!(refusals(&t.state, b).await >= before + 12);
    });
}

// ── T015: the candidate route ──────────────────────────────────────────

#[test]
fn a_strangers_candidate_fetch_is_the_same_404_as_a_random_id() {
    with(&on(), || async {
        let Two { t, b } = two("Player");
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = finished(&t.state, t.gm, &key, t.actor).await;
        let get = |id: Uuid, who: Uuid| {
            let state = t.state.clone();
            async move {
                let response = super::super::candidate::router()
                    .layer(axum::Extension(someone(who)))
                    .with_state(state)
                    .oneshot(
                        HttpRequest::builder()
                            .uri(format!("/image-generations/{id}/candidate"))
                            .body(Body::empty())
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                let status = response.status();
                let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (status, bytes)
            }
        };
        let theirs = get(job.id, b).await;
        let nothing = get(Uuid::now_v7(), b).await;
        assert_eq!(theirs.0, StatusCode::NOT_FOUND);
        assert_eq!(theirs, nothing);
        assert_eq!(get(job.id, t.gm).await.0, StatusCode::OK, "the owner's");
        assert!(refusals(&t.state, b).await >= 2);
    });
}

// ── T016: worker progress and fail on another key's job ────────────────

#[test]
fn another_keys_progress_or_fail_is_job_unknown_and_changes_nothing() {
    with(&on(), || async {
        let t = table();
        let (_, key_a) = connected_key(&t.state, t.gm).await;
        let job = admit(&t.state, &person(t.gm), portrait(t.actor, "a's"))
            .await
            .unwrap();
        let (_, body) = call(&t.state, "POST", "/local-ai/claim", Some(&key_a), json!({})).await;
        assert_eq!(body["job"]["id"], json!(job.id), "{body}");
        let b = table();
        let (_, key_b) = connected_key(&b.state, b.gm).await;
        let random = Uuid::now_v7();
        for (route, payload) in [
            ("progress", json!({"stage": "sampling", "percent": 10})),
            ("fail", json!({"code": "out_of_memory", "message": "x"})),
        ] {
            let theirs = call(
                &t.state,
                "POST",
                &format!("/local-ai/jobs/{}/{route}", job.id),
                Some(&key_b),
                payload.clone(),
            )
            .await;
            let nothing = call(
                &t.state,
                "POST",
                &format!("/local-ai/jobs/{random}/{route}"),
                Some(&key_b),
                payload,
            )
            .await;
            assert_eq!(theirs.0, StatusCode::NOT_FOUND, "{route}");
            assert_eq!(theirs, nothing, "{route}");
        }
        let after = load(&t.state, job.id).await;
        assert_eq!(after.state, jobs::RUNNING);
        assert!(refusals(&t.state, b.gm).await >= 4);
    });
}

// ── T017 (R2): a key revoked while its claim waits ─────────────────────

#[test]
fn a_key_revoked_while_its_claim_waits_is_handed_nothing() {
    with(&on(), || async {
        let t = table();
        let (key_id, key) = connected_key(&t.state, t.gm).await;
        // A second suite of A's keeps A connected, so A may still ask.
        let (_, _other) = connected_key_named(&t.state, t.gm, "laptop").await;
        let waiting = {
            let state = t.state.clone();
            let key = key.clone();
            tokio::spawn(async move {
                call(&state, "POST", "/local-ai/claim", Some(&key), json!({})).await
            })
        };
        tokio::time::sleep(Duration::from_millis(300)).await;
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        worker_keys::revoke(&mut conn, t.gm, key_id)
            .await
            .unwrap()
            .expect("revoked");
        drop(conn);
        let job = admit(&t.state, &person(t.gm), portrait(t.actor, "after"))
            .await
            .unwrap();
        let (status, body) = tokio::time::timeout(Duration::from_secs(30), waiting)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(status, StatusCode::OK, "a revoked key took {body}");
        assert!(body.get("job").is_none(), "{body}");
        assert_eq!(load(&t.state, job.id).await.state, jobs::WAITING);
    });
}

/// A second key for `user`, seen just now.
async fn connected_key_named(state: &AppState, user: Uuid, name: &str) -> (Uuid, String) {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (row, secret) = worker_keys::create(&mut conn, user, name)
        .await
        .unwrap()
        .unwrap();
    worker_keys::authenticate(&mut conn, &secret)
        .await
        .unwrap()
        .unwrap();
    (row.id, secret)
}

// ── T018 (R6): the accept guard after the owner check ──────────────────

#[test]
fn a_stranger_accepting_while_the_owner_does_reads_as_no_job() {
    with(&on(), || async {
        let Two { t, b } = two("Player");
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = finished(&t.state, t.gm, &key, t.actor).await;
        let random = Uuid::now_v7();
        let accept = |id: Uuid| {
            format!(r#"mutation {{ acceptGeneratedImage(jobId: "{id}") {{ assetId }} }}"#)
        };
        let held = t
            .state
            .image_generation
            .start_accept(job.id)
            .expect("A is using it");
        let theirs = gql(&t.state, b, &accept(job.id)).await;
        let nothing = gql(&t.state, b, &accept(random)).await;
        assert_eq!(answer(&theirs, job.id), answer(&nothing, random));
        drop(held);
        assert_eq!(load(&t.state, job.id).await.state, jobs::FINISHED);
    });
}

// ── T019 (R7): disabling an account ends its keys ──────────────────────

#[test]
fn disabling_an_account_revokes_its_keys_and_interrupts_its_jobs() {
    with(&on(), || async {
        let t = table();
        let (key_id, key) = connected_key(&t.state, t.gm).await;
        let job = admit(&t.state, &person(t.gm), portrait(t.actor, "running"))
            .await
            .unwrap();
        let (_, body) = call(&t.state, "POST", "/local-ai/claim", Some(&key), json!({})).await;
        assert_eq!(body["job"]["id"], json!(job.id), "{body}");

        let ladder = crate::moderation::standing::Ladder {
            warn_at: 1,
            suspend_publishing_at: 1,
            threshold: 0,
            lookback_days: 365,
            window_days: 30,
            requires_human: true,
        };
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        let opened = crate::moderation::standing::open_termination(
            &mut conn,
            t.gm,
            ladder,
            chrono::Utc::now(),
        )
        .await
        .unwrap()
        .expect("a window opens");
        assert!(opened.disables_account);
        let revoked_at =
            sqlx::query_scalar!("SELECT revoked_at FROM local_ai_keys WHERE id = $1", key_id)
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        drop(conn);
        assert!(revoked_at.is_some(), "the key is revoked");
        assert_eq!(load(&t.state, job.id).await.state, jobs::INTERRUPTED);
        let (status, body) = call(
            &t.state,
            "POST",
            "/local-ai/hello",
            Some(&key),
            json!({"version": "0.1.0", "capabilities": ["image_generation"], "modelLabel": "mem"}),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::UNAUTHORIZED, Some("KEY_UNKNOWN"))
        );
    });
}

#[test]
fn a_key_whose_owner_is_disabled_is_refused_even_if_unrevoked() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        sqlx::query!(
            "INSERT INTO account_terminations
                 (id, account_id, opened_at, deletion_due_at, strike_count_at_open,
                  requires_human, disables_account)
             VALUES ($1, $2, now(), now() + interval '30 days', 3, true, true)",
            Uuid::now_v7(),
            t.gm,
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let (status, body) = call(&t.state, "POST", "/local-ai/claim", Some(&key), json!({})).await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::UNAUTHORIZED, Some("KEY_UNKNOWN"))
        );
    });
}

// ── T020: never routed to another person's suite ───────────────────────

#[test]
fn work_asked_for_by_someone_without_a_suite_never_reaches_anothers() {
    with(&on(), || async {
        let Two { t, b } = two("GM");
        let (_, key) = connected_key(&t.state, t.gm).await;
        let refused = admit(&t.state, &person(b), portrait(t.actor, "b's"))
            .await
            .unwrap_err();
        assert_eq!(code(&refused), "NO_GENERATOR_CONNECTED");
        let (status, _) = call(&t.state, "POST", "/local-ai/claim", Some(&key), json!({})).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "A's suite gets nothing of B's"
        );
        assert_eq!(jobs_of(&t.state, b).await, 0);
        let listed = gql(&t.state, b, "{ myLocalAiKeys { id } }").await;
        assert!(listed.errors.is_empty(), "{:?}", listed.errors);
        assert_eq!(listed.data.into_json().unwrap()["myLocalAiKeys"], json!([]));
        // Nor can B revoke A's key: the answer of a random id.
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        let a_key = worker_keys::list(&mut conn, t.gm).await.unwrap()[0].id;
        drop(conn);
        let revoke = |id: Uuid| format!(r#"mutation {{ revokeLocalAiKey(id: "{id}") }}"#);
        let random = Uuid::now_v7();
        let theirs = gql(&t.state, b, &revoke(a_key)).await;
        let nothing = gql(&t.state, b, &revoke(random)).await;
        assert_eq!(answer(&theirs, a_key), answer(&nothing, random));
    });
}

// ── T030 (R4): a stranger's assistant gets the random id's words ───────

#[test]
fn a_strangers_assistant_gets_the_same_words_for_anothers_job_as_for_none() {
    with(&on(), || async {
        // B runs the world with A, so B's assistant reaches it.
        let Two { t, b } = two("GM");
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = finished(&t.state, t.gm, &key, t.actor).await;
        let grant = {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            connect(&mut conn, b, t.world, SCOPES, Perspective::GameMaster, None).await
        };
        let random = Uuid::now_v7();
        for (name, key_name) in [
            ("imageGenerationJob", "id"),
            ("cancelImageGeneration", "jobId"),
            ("acceptGeneratedImage", "jobId"),
            ("discardGeneratedImage", "jobId"),
            ("imageCandidateLink", "jobId"),
        ] {
            let theirs = tool(&t.state, &grant, name, json!({ key_name: job.id }))
                .await
                .unwrap_err()
                .replace(&job.id.to_string(), "<id>");
            let nothing = tool(&t.state, &grant, name, json!({ key_name: random }))
                .await
                .unwrap_err()
                .replace(&random.to_string(), "<id>");
            assert_eq!(theirs, nothing, "{name}");
        }
        let after = load(&t.state, job.id).await;
        assert_eq!(after.state, jobs::FINISHED);
        assert!(refusals(&t.state, b).await >= 10);
    });
}

// ── T032: past the limit, every path family answers with the limit ─────

#[test]
fn thirty_refusals_hold_off_every_path_family() {
    with(&on(), || async {
        let Two { t, b } = two("GM");
        let (_, key_b) = connected_key(&t.state, b).await;
        let grant = {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            connect(&mut conn, b, t.world, SCOPES, Perspective::GameMaster, None).await
        };
        let job = admit(&t.state, &person(b), portrait(t.actor, "b's own"))
            .await
            .unwrap();
        {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            for _ in 0..crate::connection_refusals::LIMIT {
                crate::connection_refusals::record(
                    &mut conn,
                    Some(b),
                    crate::connection_refusals::Kind::LocalAi,
                    "test.probe",
                )
                .await
                .unwrap();
            }
        }
        // GraphQL: even B's own job.
        let held = gql(
            &t.state,
            b,
            &format!(r#"{{ imageGenerationJob(id: "{}") {{ id }} }}"#, job.id),
        )
        .await;
        assert_eq!(
            answer(&held, job.id).1,
            format!("\"{}\"", crate::connection_refusals::RATE_LIMITED)
        );
        // The assistant surface.
        let e = tool(
            &t.state,
            &grant,
            "imageGenerationJob",
            json!({ "id": job.id }),
        )
        .await
        .unwrap_err();
        assert!(
            e.contains(crate::connection_refusals::RATE_LIMITED_MESSAGE),
            "{e}"
        );
        // The worker routes.
        let (status, body) = call(
            &t.state,
            "POST",
            &format!("/local-ai/jobs/{}/progress", job.id),
            Some(&key_b),
            json!({"stage": "sampling", "percent": 1}),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (
                StatusCode::TOO_MANY_REQUESTS,
                Some(crate::connection_refusals::RATE_LIMITED)
            )
        );
        // The candidate route.
        let response = super::super::candidate::router()
            .layer(axum::Extension(someone(b)))
            .with_state(t.state.clone())
            .oneshot(
                HttpRequest::builder()
                    .uri(format!("/image-generations/{}/candidate", job.id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    });
}
