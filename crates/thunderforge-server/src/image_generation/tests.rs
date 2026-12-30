//! Spec 112's server tests: worker keys, admission, the worker routes,
//! candidates, accept, the sweep, and a real worker over the `mem`
//! generator.
//!
//! Each test runs under [`thread_env`] on a current-thread runtime, so the
//! flag and the limits it sets are seen by this test alone: other tests'
//! jobs in the shared database never move this one's day limits.

use std::future::Future;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request as HttpRequest, StatusCode, header};
use serde_json::{Value, json};
use thunderforge_imagegen::imagegen::{DynImageGenerator, ImageGenerator as _};
use tower::ServiceExt;
use uuid::Uuid;

use super::admission::{Request, Requester, admit};
use super::targets::{Target, TargetKind};
use super::{accept, jobs, sweep, worker_keys};
use crate::auth_middleware::AuthenticatedUser;
use crate::settings::test_env::thread_env;
use crate::state::AppState;
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world, test_db,
};
use crate::test_support::{test_app_state, tiny_png_bytes};

const FLAG: &str = "THUNDERFORGE_FEATURE_IMAGE_GENERATION";

/// Reference pictures on, and what they need.
pub(crate) const REFERENCES_ON: &[(&str, Option<&str>)] = &[
    (FLAG, Some("true")),
    ("THUNDERFORGE_FEATURE_PICTURE_REFERENCES", Some("true")),
];

/// The flag on, and limits no other test's rows can reach.
pub(crate) fn on() -> Vec<(&'static str, Option<&'static str>)> {
    vec![
        (FLAG, Some("true")),
        // Said, not unset: another test may have stored the switch as on.
        ("THUNDERFORGE_FEATURE_PICTURE_REFERENCES", Some("false")),
        ("THUNDERFORGE_IMAGEGEN_DAILY_PER_INSTANCE", Some("100000")),
        ("THUNDERFORGE_IMAGEGEN_DAILY_PER_USER", Some("40")),
        ("THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER", Some("1")),
        (
            "THUNDERFORGE_IMAGEGEN_REFUSED_TERMS",
            Some("forbidden thing\nOther Word"),
        ),
    ]
}

pub(crate) fn with<F, Fut>(vars: &[(&str, Option<&str>)], body: F)
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = ()>,
{
    thread_env(vars, || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime")
            .block_on(body());
    });
}

pub(crate) fn code(e: &async_graphql::Error) -> String {
    code_in(e.extensions.as_ref())
}

/// The code a GraphQL call was refused with.
pub(super) fn refused(response: &async_graphql::Response) -> String {
    code_in(
        response
            .errors
            .first()
            .expect("refused")
            .extensions
            .as_ref(),
    )
}

fn code_in(extensions: Option<&async_graphql::ErrorExtensionValues>) -> String {
    extensions
        .and_then(|x| x.get("code"))
        .map(|v| v.to_string().trim_matches('"').to_owned())
        .unwrap_or_default()
}

pub(crate) struct Table {
    pub(crate) state: AppState,
    pub(crate) gm: Uuid,
    pub(crate) world: Uuid,
    pub(crate) actor: Uuid,
}

pub(crate) fn table() -> Table {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let actor = insert_test_actor(&mut db, world, scene, gm);
    Table {
        state,
        gm,
        world,
        actor,
    }
}

pub(crate) fn person(user_id: Uuid) -> Requester {
    Requester {
        user_id,
        is_admin: false,
        connection_id: None,
        assistant_client: None,
    }
}

pub(crate) fn portrait(actor: Uuid, prompt: &str) -> Request {
    Request {
        target: Target::new(TargetKind::Actor, actor, Some("portrait".into())).unwrap(),
        prompt: prompt.to_owned(),
        negative_prompt: None,
        shape: None,
        seed: Some(7),
        drawing: Default::default(),
    }
}

/// A key for `user`, seen just now (as a worker's hello would).
pub(crate) async fn connected_key(state: &AppState, user: Uuid) -> (Uuid, String) {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (row, secret) = worker_keys::create(&mut conn, user, "desktop")
        .await
        .unwrap()
        .unwrap();
    worker_keys::authenticate(&mut conn, &secret)
        .await
        .unwrap()
        .unwrap();
    (row.id, secret)
}

async fn jobs_of(state: &AppState, user: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM image_generation_jobs WHERE requested_by = $1"#,
        user
    )
    .fetch_one(&state.pg)
    .await
    .unwrap()
}

/// Calls a worker route.
pub(crate) async fn call(
    state: &AppState,
    method: &str,
    path: &str,
    key: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut request = HttpRequest::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(key) = key {
        request = request.header(header::AUTHORIZATION, format!("Bearer {key}"));
    }
    let response = super::worker_routes::router()
        .merge(crate::image_upload_tickets::router())
        .with_state(state.clone())
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

pub(crate) async fn put_picture(
    state: &AppState,
    url: &str,
    content_type: &str,
    bytes: Vec<u8>,
) -> (StatusCode, Value) {
    let path = url.strip_prefix("/api").unwrap_or(url);
    let response = crate::image_upload_tickets::router()
        .with_state(state.clone())
        .oneshot(
            HttpRequest::builder()
                .method("PUT")
                .uri(path)
                .header(header::CONTENT_TYPE, content_type)
                .header("x-seed-used", "4242")
                .body(Body::from(bytes))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

// ── worker keys (T017) ──────────────────────────────────────────────────

#[test]
fn a_key_is_shown_once_hashed_and_at_most_five() {
    with(&on(), || async {
        let t = table();
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        let (row, secret) = worker_keys::create(&mut conn, t.gm, "desktop")
            .await
            .unwrap()
            .unwrap();
        assert!(secret.starts_with("tfai_"), "{secret}");
        let stored: Vec<u8> =
            sqlx::query_scalar!("SELECT token_hash FROM local_ai_keys WHERE id = $1", row.id)
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert_ne!(stored, secret.as_bytes(), "the secret is not stored");
        assert_eq!(
            worker_keys::create(&mut conn, t.gm, "Desktop")
                .await
                .unwrap(),
            Err(worker_keys::CreateRefusal::NameTaken)
        );
        for n in 0..4 {
            worker_keys::create(&mut conn, t.gm, &format!("box {n}"))
                .await
                .unwrap()
                .unwrap();
        }
        assert_eq!(
            worker_keys::create(&mut conn, t.gm, "sixth").await.unwrap(),
            Err(worker_keys::CreateRefusal::TooMany)
        );
        let listed = worker_keys::list(&mut conn, t.gm).await.unwrap();
        assert_eq!(listed.len(), 5);
        assert!(!listed.iter().any(|k| k.connected(chrono::Utc::now())));

        // Revoked: unknown to the routes, and a slot frees.
        worker_keys::revoke(&mut conn, t.gm, row.id)
            .await
            .unwrap()
            .unwrap();
        assert!(
            worker_keys::authenticate(&mut conn, &secret)
                .await
                .unwrap()
                .is_none()
        );
        // Someone else's key is not theirs to revoke.
        let other = listed[0].id;
        let stranger = Uuid::now_v7();
        assert!(
            worker_keys::revoke(&mut conn, stranger, other)
                .await
                .unwrap()
                .is_none()
        );
    });
}

#[test]
fn keys_through_graphql_return_the_secret_once_and_refuse_while_off() {
    with(&on(), || async {
        let t = table();
        let schema = async_graphql::Schema::build(
            crate::graphql::QueryRoot::default(),
            crate::graphql::MutationRoot::default(),
            crate::graphql::SubscriptionRoot,
        )
        .data(t.state.clone())
        .finish();
        let me = AuthenticatedUser {
            user_id: t.gm,
            session_id: Uuid::now_v7(),
            expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
            is_admin: false,
            role: "Player".into(),
            disabled: false,
        };
        let made = schema
            .execute(
                async_graphql::Request::new(
                    r#"mutation { createLocalAiKey(name: "desk") { secret key { id name connected } } }"#,
                )
                .data(me.clone()),
            )
            .await;
        assert!(made.errors.is_empty(), "{:?}", made.errors);
        let made = made.data.into_json().unwrap();
        assert!(
            made["createLocalAiKey"]["secret"]
                .as_str()
                .unwrap()
                .starts_with("tfai_")
        );
        let listed = schema
            .execute(
                async_graphql::Request::new("{ myLocalAiKeys { id name connected } }")
                    .data(me.clone()),
            )
            .await;
        let listed = listed.data.into_json().unwrap();
        assert_eq!(listed["myLocalAiKeys"].as_array().unwrap().len(), 1);
        assert!(!listed.to_string().contains("tfai_"), "never shown again");
    });
    with(&[(FLAG, Some("false"))], || async {
        let t = table();
        let schema = async_graphql::Schema::build(
            crate::graphql::QueryRoot::default(),
            crate::graphql::MutationRoot::default(),
            crate::graphql::SubscriptionRoot,
        )
        .data(t.state.clone())
        .finish();
        let refused = schema
            .execute(
                async_graphql::Request::new(
                    r#"mutation { createLocalAiKey(name: "x") { secret } }"#,
                )
                .data(AuthenticatedUser {
                    user_id: t.gm,
                    session_id: Uuid::now_v7(),
                    expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
                    is_admin: false,
                    role: "Player".into(),
                    disabled: false,
                }),
            )
            .await;
        assert_eq!(
            refused.errors[0]
                .extensions
                .as_ref()
                .and_then(|e| e.get("code"))
                .map(|v| v.to_string()),
            Some("\"FEATURE_OFF\"".to_owned())
        );
    });
}

// ── admission (T018, T019) ──────────────────────────────────────────────

#[test]
fn admission_refuses_in_order_and_stores_nothing() {
    with(&[(FLAG, Some("false"))], || async {
        let t = table();
        let e = admit(&t.state, &person(t.gm), portrait(t.actor, "a knight"))
            .await
            .unwrap_err();
        assert_eq!(code(&e), "FEATURE_OFF");
        assert_eq!(jobs_of(&t.state, t.gm).await, 0);
    });
    with(&on(), || async {
        let t = table();
        // A stranger: the target's own upload check refuses.
        let stranger = insert_test_user(&mut test_db());
        let e = admit(&t.state, &person(stranger), portrait(t.actor, "a knight"))
            .await
            .unwrap_err();
        assert_ne!(code(&e), "", "{e:?}");
        assert_ne!(code(&e), "NO_GENERATOR_CONNECTED");

        // Prompt rules come before the generator.
        let e = admit(&t.state, &person(t.gm), portrait(t.actor, "  "))
            .await
            .unwrap_err();
        assert_eq!(code(&e), "PROMPT_INVALID");
        let long = "x".repeat(2001);
        let e = admit(&t.state, &person(t.gm), portrait(t.actor, &long))
            .await
            .unwrap_err();
        assert_eq!(code(&e), "PROMPT_INVALID");
        let e = admit(
            &t.state,
            &person(t.gm),
            portrait(t.actor, "A FORBIDDEN THING in a hat"),
        )
        .await
        .unwrap_err();
        assert_eq!(code(&e), "PROMPT_REFUSED");
        assert!(
            !e.message.to_lowercase().contains("forbidden"),
            "never says which term"
        );

        // No generator connected.
        let e = admit(&t.state, &person(t.gm), portrait(t.actor, "a knight"))
            .await
            .unwrap_err();
        assert_eq!(code(&e), "NO_GENERATOR_CONNECTED");
        assert!(e.message.contains("Profile → Connections"), "{}", e.message);
        assert_eq!(jobs_of(&t.state, t.gm).await, 0);

        // Connected: admitted, with the default shape for a portrait.
        connected_key(&t.state, t.gm).await;
        let job = admit(&t.state, &person(t.gm), portrait(t.actor, "a knight"))
            .await
            .unwrap();
        assert_eq!(job.state, jobs::WAITING);
        assert_eq!(
            (job.shape.as_str(), job.width, job.height),
            ("portrait", 832, 1216)
        );
        assert_eq!(job.world_id, t.world);

        // One in flight is the limit.
        let e = admit(&t.state, &person(t.gm), portrait(t.actor, "another"))
            .await
            .unwrap_err();
        assert_eq!(code(&e), "ALREADY_GENERATING");
        assert!(
            e.extensions
                .as_ref()
                .and_then(|x| x.get("retryAfterSeconds"))
                .is_some()
        );
        assert_eq!(jobs_of(&t.state, t.gm).await, 1);
    });
}

#[test]
fn the_daily_limit_says_when_to_try_again() {
    let mut vars = on();
    vars.push(("THUNDERFORGE_IMAGEGEN_DAILY_PER_USER", Some("1")));
    vars.push(("THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER", Some("4")));
    with(&vars, || async {
        let t = table();
        connected_key(&t.state, t.gm).await;
        let first = admit(&t.state, &person(t.gm), portrait(t.actor, "one"))
            .await
            .unwrap();
        // Cancelled while waiting: not counted, so the day still has room.
        accept::cancel(&t.state, t.gm, first.id).await.unwrap();
        let second = admit(&t.state, &person(t.gm), portrait(t.actor, "two"))
            .await
            .unwrap();
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        jobs::end(
            &mut conn,
            second.id,
            &[jobs::WAITING],
            jobs::FAILED,
            Some("other"),
            None,
            true,
        )
        .await
        .unwrap();
        drop(conn);
        let e = admit(&t.state, &person(t.gm), portrait(t.actor, "three"))
            .await
            .unwrap_err();
        assert_eq!(code(&e), "DAILY_LIMIT");
        let retry = e
            .extensions
            .as_ref()
            .unwrap()
            .get("retryAfterSeconds")
            .unwrap();
        let retry: i64 = retry.to_string().parse().unwrap();
        assert!(retry > 86_000 && retry <= 86_400, "{retry}");
    });
}

// ── worker routes and candidates (T021, T022) ───────────────────────────

#[test]
fn the_worker_routes_hand_out_only_the_owners_jobs() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let (status, body) = call(
            &t.state,
            "POST",
            "/local-ai/hello",
            Some("tfai_nope"),
            json!({
                "version": "0.1.0", "capabilities": ["image_generation"], "modelLabel": "mem"
            }),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::UNAUTHORIZED, Some("KEY_UNKNOWN"))
        );
        let (status, body) = call(
            &t.state,
            "POST",
            "/local-ai/hello",
            Some(&key),
            json!({
                "version": "0.1.0", "capabilities": ["image_generation", "later"],
                "modelLabel": "mem", "workflowFingerprint": "sha256:ab", "capacity": 1
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["keyName"], "desktop");

        // Someone else's job is never claimed by this key.
        let other = table();
        connected_key(&other.state, other.gm).await;
        admit(
            &other.state,
            &person(other.gm),
            portrait(other.actor, "theirs"),
        )
        .await
        .unwrap();
        let job = admit(&t.state, &person(t.gm), portrait(t.actor, "mine"))
            .await
            .unwrap();
        let (status, body) = call(&t.state, "POST", "/local-ai/claim", Some(&key), json!({})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["job"]["id"], json!(job.id));
        assert_eq!(body["job"]["prompt"], "mine");
        assert_eq!(body["job"]["kind"], "image_generation");
        let url = body["job"]["upload"]["url"].as_str().unwrap().to_owned();
        assert!(url.starts_with("/api/image-uploads/"), "{url}");

        let (status, body) = call(
            &t.state,
            "POST",
            &format!("/local-ai/jobs/{}/progress", job.id),
            Some(&key),
            json!({"stage": "sampling", "percent": 40}),
        )
        .await;
        assert_eq!(
            (status, body["cancel"].as_bool()),
            (StatusCode::OK, Some(false))
        );

        // A picture that is not one ends the job, unusable.
        let (status, _) = put_picture(&t.state, &url, "image/png", b"nope".to_vec()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        let ended = jobs::load(&mut conn, job.id).await.unwrap().unwrap();
        assert_eq!(
            (ended.state.as_str(), ended.reason_code.as_deref()),
            ("failed", Some("unusable_picture"))
        );
    });
}

#[test]
fn a_picture_becomes_a_candidate_and_accepting_puts_it_on_the_actor() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = admit(&t.state, &person(t.gm), portrait(t.actor, "a knight"))
            .await
            .unwrap();
        let (_, body) = call(&t.state, "POST", "/local-ai/claim", Some(&key), json!({})).await;
        let url = body["job"]["upload"]["url"].as_str().unwrap().to_owned();
        let (status, body) = put_picture(&t.state, &url, "image/png", tiny_png_bytes()).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body, json!({"kind": "generation", "jobId": job.id}));

        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        let finished = jobs::load(&mut conn, job.id).await.unwrap().unwrap();
        drop(conn);
        assert_eq!(finished.state, jobs::FINISHED);
        assert_eq!(finished.seed_used, Some(4242));
        assert!(
            finished
                .candidate_key
                .as_deref()
                .unwrap()
                .starts_with("generated/")
        );

        // The ticket was one use.
        let (status, _) = put_picture(&t.state, &url, "image/png", tiny_png_bytes()).await;
        assert_eq!(status, StatusCode::GONE);

        // Nothing on the actor until accepted.
        let before = crate::graphql::mutations_actor_images::actor_images_impl(&t.state, t.actor)
            .await
            .unwrap();
        assert!(before.iter().all(|i| i.role != "portrait"));

        // Only the requester may accept.
        let stranger = insert_test_user(&mut test_db());
        let e = accept::accept(&t.state, stranger, false, None, job.id, false)
            .await
            .unwrap_err();
        assert_eq!(code(&e), "JOB_UNKNOWN");

        let accepted = accept::accept(&t.state, t.gm, false, None, job.id, false)
            .await
            .unwrap();
        assert!(accepted.attached);
        assert_eq!(accepted.asset_kind, "actor_image");
        let after = crate::graphql::mutations_actor_images::actor_images_impl(&t.state, t.actor)
            .await
            .unwrap();
        assert!(
            after
                .iter()
                .any(|i| i.role == "portrait" && i.asset_id == accepted.asset_id)
        );
        let e = accept::accept(&t.state, t.gm, false, None, job.id, false)
            .await
            .unwrap_err();
        assert_eq!(code(&e), "JOB_NOT_FINISHED");
    });
}

#[test]
fn cancelling_tells_the_worker_and_a_late_picture_is_refused() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let job = admit(&t.state, &person(t.gm), portrait(t.actor, "a knight"))
            .await
            .unwrap();
        let (_, body) = call(&t.state, "POST", "/local-ai/claim", Some(&key), json!({})).await;
        let url = body["job"]["upload"]["url"].as_str().unwrap().to_owned();
        let cancelled = accept::cancel(&t.state, t.gm, job.id).await.unwrap();
        assert_eq!(cancelled.state, jobs::CANCELLED);
        let (_, body) = call(
            &t.state,
            "POST",
            &format!("/local-ai/jobs/{}/progress", job.id),
            Some(&key),
            json!({"stage": "sampling"}),
        )
        .await;
        assert_eq!(body["cancel"], true);
        let (status, body) = put_picture(&t.state, &url, "image/png", tiny_png_bytes()).await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::GONE, Some("JOB_ENDED"))
        );
    });
}

#[test]
fn the_routes_answer_feature_off_while_off() {
    with(&[(FLAG, Some("false"))], || async {
        let t = table();
        let (status, body) = call(
            &t.state,
            "POST",
            "/local-ai/claim",
            Some("tfai_x"),
            json!({}),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::SERVICE_UNAVAILABLE, Some("FEATURE_OFF"))
        );
    });
}

// ── the sweep (T023) ────────────────────────────────────────────────────

#[test]
fn the_sweep_interrupts_unclaimed_jobs_and_expires_candidates() {
    with(&on(), || async {
        let t = table();
        connected_key(&t.state, t.gm).await;
        let job = admit(&t.state, &person(t.gm), portrait(t.actor, "a knight"))
            .await
            .unwrap();
        sqlx::query!(
            "UPDATE image_generation_jobs SET created_at = now() - interval '31 seconds'
             WHERE id = $1",
            job.id
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let swept = sweep::run_once(&t.state).await.unwrap();
        assert!(swept.interrupted.contains(&job.id));
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        let row = jobs::load(&mut conn, job.id).await.unwrap().unwrap();
        assert_eq!(
            (row.state.as_str(), row.reason_code.as_deref()),
            ("interrupted", Some("not_claimed"))
        );
        let counted: bool = sqlx::query_scalar!(
            "SELECT counts_against_limit FROM image_generation_jobs WHERE id = $1",
            job.id
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert!(!counted, "an interrupted job is not counted");

        // A finished candidate past its day expires.
        let next = {
            drop(conn);
            admit(&t.state, &person(t.gm), portrait(t.actor, "again"))
                .await
                .unwrap()
        };
        sqlx::query!(
            "UPDATE image_generation_jobs
             SET state = 'finished', candidate_key = NULL,
                 candidate_expires_at = now() - interval '1 second'
             WHERE id = $1",
            next.id
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        let swept = sweep::run_once(&t.state).await.unwrap();
        assert!(swept.expired.contains(&next.id));
        let e = accept::accept(&t.state, t.gm, false, None, next.id, false)
            .await
            .unwrap_err();
        assert_eq!(code(&e), "CANDIDATE_EXPIRED");
    });
}

// ── a real worker (T024) ────────────────────────────────────────────────

/// Serves the worker routes and the ticket route on a free port.
async fn serve(state: &AppState) -> String {
    let app = axum::Router::new().nest(
        "/api",
        super::worker_routes::router()
            .merge(crate::image_upload_tickets::router())
            .with_state(state.clone()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

#[test]
fn the_mem_worker_makes_a_picture_end_to_end() {
    with(&on(), || async {
        let t = table();
        let base = serve(&t.state).await;
        let (_, key) = connected_key(&t.state, t.gm).await;
        let shutdown = tokio_util::sync::CancellationToken::new();
        let generator = thunderforge_imagegen::painter::TestPainter::new();
        let config =
            thunderforge_imagegen::worker::WorkerConfig::new(url::Url::parse(&base).unwrap(), key);
        let worker = tokio::spawn(thunderforge_imagegen::worker::run(
            config,
            DynImageGenerator::new(generator.clone()),
            shutdown.clone(),
        ));
        // Wait for the hello.
        for _ in 0..50 {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            if worker_keys::connected_model(&mut conn, t.gm)
                .await
                .unwrap()
                .is_some()
            {
                break;
            }
            drop(conn);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let job = admit(&t.state, &person(t.gm), portrait(t.actor, "a knight"))
            .await
            .unwrap();
        let mut done = super::graphql::job_after_wait(&t.state, t.gm, job.id, Duration::ZERO, None)
            .await
            .unwrap();
        for _ in 0..10 {
            if !matches!(done.state.as_str(), "waiting" | "running") {
                break;
            }
            done = super::graphql::job_after_wait(
                &t.state,
                t.gm,
                job.id,
                Duration::from_secs(5),
                None,
            )
            .await
            .unwrap();
        }
        assert_eq!(done.state, jobs::FINISHED, "{done:?}");
        assert_eq!(
            done.model_label.as_deref(),
            Some(generator.describe().model_label.as_str())
        );
        assert!(done.seed_used.is_some());
        shutdown.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(5), worker).await;
    });
}

#[path = "tests_flows.rs"]
mod flows;

#[path = "tests_mcp.rs"]
pub(crate) mod mcp;

#[path = "tests_prompt.rs"]
mod prompt;

#[path = "tests_references.rs"]
mod references;

#[path = "connection_paths_tests.rs"]
mod connection_paths;

#[path = "report_tests.rs"]
mod reports;

#[path = "tests_depicted.rs"]
mod depicted;
#[path = "../picture_references/leak_tests.rs"]
mod leaks;
#[path = "tests_references_mcp.rs"]
mod references_mcp;
#[path = "tests_several.rs"]
mod several;
#[path = "tests_sheets.rs"]
mod sheets;
#[path = "tests_views.rs"]
mod views;
