//! Spec 117 T017: a candidate link, issued only to the requester of a
//! waiting picture, fetched once, within ten minutes.

use axum::body::Body;
use axum::http::{Request as HttpRequest, StatusCode, header};
use chrono::{Duration, Utc};
use tower::ServiceExt;
use uuid::Uuid;

use super::*;
use crate::storage::rustfs::{self, RustFsConfig};
use crate::test_support::pg::{
    TestDb, insert_test_actor, insert_test_scene, insert_test_user, insert_test_world, test_db,
};
use crate::test_support::{test_app_state, tiny_png_bytes};

fn code(e: &async_graphql::Error) -> String {
    e.extensions
        .as_ref()
        .and_then(|x| x.get("code"))
        .map(|v| v.to_string().trim_matches('"').to_owned())
        .unwrap_or_default()
}

/// A finished portrait `gm` asked for, its candidate stored.
async fn waiting_picture(state: &AppState, db: &mut TestDb, gm: Uuid) -> Uuid {
    let world = insert_test_world(db, gm);
    let scene = insert_test_scene(db, world, gm);
    let actor = insert_test_actor(db, world, scene, gm);
    let job = Uuid::now_v7();
    let key = super::super::candidate_key(job);
    let cfg = RustFsConfig::resolve(state).await;
    rustfs::write_object(&cfg, &key, tiny_png_bytes(), "image/png")
        .await
        .expect("stored candidate");
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    sqlx::query!(
        "INSERT INTO image_generation_jobs
           (id, world_id, target_kind, target_id, target_role, requested_by, requested_by_name,
            prompt, shape, width, height, state, deadline_at, candidate_key,
            candidate_content_type, candidate_expires_at, finished_at)
         VALUES ($1, $2, 'actor', $3, 'portrait', $4, 'GM', 'a knight', 'portrait', 512, 768,
                 'finished', now() + interval '1 hour', $5, 'image/png',
                 now() + interval '1 day', now())",
        job,
        world,
        actor,
        gm,
        key,
    )
    .execute(&mut *conn)
    .await
    .expect("job");
    job
}

async fn fetch(state: &AppState, url: &str) -> (StatusCode, Option<String>, Vec<u8>) {
    let path = url.split("/api").nth(1).expect("an /api path").to_owned();
    let response = router()
        .with_state(state.clone())
        .oneshot(
            HttpRequest::builder()
                .uri(path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    (status, content_type, bytes)
}

async fn mint(state: &AppState, user: Uuid, job: Uuid) -> Result<String, async_graphql::Error> {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    issue(&mut conn, user, job, None, Utc::now())
        .await
        .map(|(token, _)| link_url(Some("https://vtt.example/"), &token))
}

#[tokio::test]
async fn a_link_serves_the_picture_once() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let job = waiting_picture(&state, &mut db, gm).await;

    let url = mint(&state, gm, job).await.unwrap();
    assert!(
        url.starts_with("https://vtt.example/api/image-candidate-links/"),
        "{url}"
    );
    let (status, content_type, bytes) = fetch(&state, &url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type.as_deref(), Some("image/png"));
    assert_eq!(bytes, tiny_png_bytes());
    assert_eq!(
        fetch(&state, &url).await.0,
        StatusCode::NOT_FOUND,
        "one fetch"
    );

    // Only the hash is kept.
    let token = url.rsplit('/').next().unwrap().to_owned();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let mut kept = Vec::new();
    for stored in [token.as_bytes().to_vec(), hash_secret(&token)] {
        kept.push(
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM image_candidate_links WHERE token_hash = $1"#,
                stored
            )
            .fetch_one(&mut *conn)
            .await
            .unwrap(),
        );
    }
    assert_eq!(kept, [0, 1], "the hash is kept, never the secret");
}

#[tokio::test]
async fn only_the_requester_of_a_waiting_picture_gets_a_link() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let other = insert_test_user(&mut db);
    let job = waiting_picture(&state, &mut db, gm).await;

    assert_eq!(
        code(&mint(&state, other, job).await.unwrap_err()),
        "JOB_UNKNOWN"
    );
    assert_eq!(
        code(&mint(&state, gm, Uuid::now_v7()).await.unwrap_err()),
        "JOB_UNKNOWN"
    );

    let url = mint(&state, gm, job).await.unwrap();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    sqlx::query!(
        "UPDATE image_generation_jobs SET state = 'discarded' WHERE id = $1",
        job
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);
    // Discarding ends the link already given, and no new one is issued.
    assert_eq!(fetch(&state, &url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        code(&mint(&state, gm, job).await.unwrap_err()),
        "JOB_UNKNOWN"
    );
}

#[tokio::test]
async fn a_link_lapses_after_ten_minutes() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let job = waiting_picture(&state, &mut db, gm).await;
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (token, expires_at) = issue(&mut conn, gm, job, None, Utc::now() - Duration::minutes(11))
        .await
        .unwrap();
    drop(conn);
    assert!(expires_at < Utc::now());
    assert_eq!(
        fetch(&state, &link_url(None, &token)).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        fetch(&state, &link_url(None, "made-up")).await.0,
        StatusCode::NOT_FOUND
    );
}
