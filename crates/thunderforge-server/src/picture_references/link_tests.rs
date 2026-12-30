//! Spec 129 T056: a link to an approved picture is good for one fetch,
//! within ten minutes, while its person may still see it.

use axum::body::Body;
use axum::http::Request as HttpRequest;
use chrono::Duration;
use tower::ServiceExt;

use super::super::tests::{Room, code, room};
use super::*;

fn who(user_id: Uuid) -> Requester {
    Requester {
        user_id,
        is_admin: false,
        connection_id: None,
        assistant_client: None,
    }
}

async fn mint(room: &Room, user: Uuid, version: Uuid) -> GraphQLResult<String> {
    let mut conn = crate::db::acquire(&room.state.pg).await.unwrap();
    issue(&mut conn, &who(user), version, Utc::now())
        .await
        .map(|(token, _)| link_url(Some("https://vtt.example/"), &token))
}

async fn fetch(room: &Room, url: &str) -> Response {
    let path = url.split("/api").nth(1).expect("an /api path").to_owned();
    router()
        .with_state(room.state.clone())
        .oneshot(
            HttpRequest::builder()
                .uri(path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn a_link_serves_the_picture_once() {
    let room = room();
    let sheet = room.sheet().await;
    let url = mint(&room, room.gm, sheet.id).await.unwrap();
    assert!(url.starts_with("https://vtt.example/api/picture-reference-links/"));
    let first = fetch(&room, &url).await;
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(first.headers()[header::CONTENT_TYPE], "image/webp");
    assert_eq!(first.headers()[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(fetch(&room, &url).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_whoever_may_change_it_gets_a_link() {
    let room = room();
    let sheet = room.sheet().await;
    let player = room.member();
    let hidden = mint(&room, player, sheet.id).await.unwrap_err();
    let absent = mint(&room, player, Uuid::now_v7()).await.unwrap_err();
    assert_eq!(hidden.message, absent.message);
    assert_eq!(code(&hidden), code(&absent));
    room.grant_actor(player).await;
    assert!(mint(&room, player, sheet.id).await.is_ok());
}

#[tokio::test]
async fn an_expired_link_and_lost_rights_serve_nothing() {
    let room = room();
    let sheet = room.sheet().await;
    let old = {
        let mut conn = crate::db::acquire(&room.state.pg).await.unwrap();
        let then = Utc::now() - LIFETIME - Duration::seconds(1);
        let (token, _) = issue(&mut conn, &who(room.gm), sheet.id, then)
            .await
            .unwrap();
        link_url(None, &token)
    };
    assert_eq!(fetch(&room, &old).await.status(), StatusCode::NOT_FOUND);

    let editor = room.member();
    room.grant_actor(editor).await;
    let url = mint(&room, editor, sheet.id).await.unwrap();
    sqlx::query!(
        "DELETE FROM world_actor_permissions WHERE actor_id = $1 AND user_id = $2",
        room.actor,
        editor
    )
    .execute(&room.state.pg)
    .await
    .unwrap();
    assert_eq!(fetch(&room, &url).await.status(), StatusCode::NOT_FOUND);

    let url = mint(&room, room.gm, sheet.id).await.unwrap();
    room.take_down(sheet.id).await;
    assert_eq!(fetch(&room, &url).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        fetch(&room, "/api/picture-reference-links/nonsense")
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}
