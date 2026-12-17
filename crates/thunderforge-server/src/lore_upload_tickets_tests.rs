//! Spec 110: a ticket works once, for 10 minutes, as the person who asked,
//! re-checked when it is used; every refusal is its own clear answer, and
//! only a stored image uses it up.

use std::collections::BTreeSet;

use async_graphql::{EmptySubscription, Schema};
use axum::http::Request;
use chrono::Duration;
use serde_json::{Map, Value, json};
use tower::ServiceExt;

use super::*;
use crate::graphql::mutations_lore::{CreateLoreEntryInput, create_lore_entry_impl};
use crate::graphql::mutations_lore_images::request_lore_image_upload_impl;
use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::executor::{Call, ThunderForgeExecutor};
use crate::mcp::grant::{McpGrant, Perspective, WorldGrant};
use crate::mcp::oauth::store::{ApprovedWorld, AuthorizeRequest, Registration};
use crate::mcp::oauth::store_pg as oauth;
use crate::mcp::tools::{McpSurface, build_request};
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, remove_test_world_member,
    test_db,
};
use crate::test_support::{test_app_state, tiny_png_bytes};

const ORIGIN: &str = "https://vtt.example";

async fn entry(state: &AppState, owner: Uuid, world: Uuid) -> Uuid {
    create_lore_entry_impl(
        state,
        owner,
        false,
        CreateLoreEntryInput {
            world_id: world,
            title: "The Gilded Tankard".to_string(),
            content: None,
            hidden: None,
        },
    )
    .await
    .unwrap()
    .id
}

/// Asks for a ticket as `user` through a session, returning its secret.
async fn ticket(state: &AppState, user: Uuid, entry: Uuid) -> String {
    let issued = request_lore_image_upload_impl(state, user, false, None, Some(ORIGIN), entry)
        .await
        .expect("a ticket");
    let prefix = format!("{ORIGIN}/api{ROUTE_PREFIX}/");
    assert!(issued.url.starts_with(&prefix), "{}", issued.url);
    assert_eq!(issued.lore_entry_id, entry);
    issued.url[prefix.len()..].to_owned()
}

/// `PUT`s `body` to the ticket's route; the status and the JSON answer.
async fn put(
    state: &AppState,
    token: &str,
    content_type: Option<&str>,
    content_length: Option<usize>,
    body: Vec<u8>,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("PUT")
        .uri(format!("{ROUTE_PREFIX}/{token}"));
    if let Some(ct) = content_type {
        request = request.header(header::CONTENT_TYPE, ct);
    }
    if let Some(len) = content_length {
        request = request.header(header::CONTENT_LENGTH, len);
    }
    let response = router()
        .with_state(state.clone())
        .oneshot(request.body(Body::from(body)).unwrap())
        .await
        .expect("the router answers");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn row(state: &AppState, token: &str) -> (Option<DateTime<Utc>>, Option<Uuid>) {
    let r = sqlx::query!(
        "SELECT used_at, asset_id FROM lore_image_upload_tickets WHERE token_hash = $1",
        hash_secret(token),
    )
    .fetch_one(&state.pg)
    .await
    .unwrap();
    (r.used_at, r.asset_id)
}

#[tokio::test]
async fn a_ticket_stores_one_image_then_is_used() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let entry = entry(&state, gm, world).await;
    let token = ticket(&state, gm, entry).await;

    let (status, body) = put(&state, &token, Some("image/png"), None, tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let asset: Uuid = body["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(body["loreEntryId"], json!(entry));
    assert_eq!(body["url"], json!(format!("/lore-assets/{asset}")));
    let owner = sqlx::query_scalar!(
        "SELECT lore_entry_id FROM world_lore_image_assets WHERE id = $1",
        asset
    )
    .fetch_one(&state.pg)
    .await
    .unwrap();
    assert_eq!(owner, entry);
    let (used, stored) = row(&state, &token).await;
    assert!(used.is_some());
    assert_eq!(stored, Some(asset));

    let (status, body) = put(&state, &token, Some("image/png"), None, tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::GONE);
    assert_eq!(body["code"], "TICKET_USED");
}

#[tokio::test]
async fn an_unknown_or_expired_ticket_is_refused() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let entry = entry(&state, gm, world).await;

    let (status, body) = put(
        &state,
        "not-a-ticket",
        Some("image/png"),
        None,
        tiny_png_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "TICKET_UNKNOWN");

    let issued = {
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let long_ago = Utc::now() - LIFETIME - Duration::seconds(1);
        issue(&mut conn, gm, entry, false, None, long_ago)
            .await
            .unwrap()
    };
    let (status, body) = put(
        &state,
        &issued.token,
        Some("image/png"),
        None,
        tiny_png_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::GONE);
    assert_eq!(body["code"], "TICKET_EXPIRED");
}

#[tokio::test]
async fn rights_are_checked_again_when_the_ticket_is_used() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let entry = entry(&state, owner, world).await;
    let gm = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, gm, "GM");
    let token = ticket(&state, gm, entry).await;

    remove_test_world_member(&mut db, world, gm);
    let (status, body) = put(&state, &token, Some("image/png"), None, tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let count = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM world_lore_image_assets WHERE lore_entry_id = $1"#,
        entry
    )
    .fetch_one(&state.pg)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn a_player_who_may_not_edit_gets_no_ticket() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let entry = entry(&state, owner, world).await;
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, player, "Player");

    let refused = request_lore_image_upload_impl(&state, player, false, None, None, entry).await;
    assert!(matches!(refused, Err(UploadLoreImageError::Forbidden)));
}

#[tokio::test]
async fn a_wrong_file_is_refused_and_leaves_the_ticket_usable() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let entry = entry(&state, gm, world).await;
    let token = ticket(&state, gm, entry).await;

    let (status, body) = put(&state, &token, Some("text/plain"), None, b"hi".to_vec()).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(body["code"], "NOT_AN_IMAGE");
    let (status, body) = put(&state, &token, None, None, tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(body["code"], "NOT_AN_IMAGE");

    let (status, body) = put(
        &state,
        &token,
        Some("image/png"),
        None,
        b"not a png at all".to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "UNREADABLE_IMAGE");

    // Declared too large: refused before the body is read.
    let (status, body) = put(
        &state,
        &token,
        Some("image/png"),
        Some(MAX_LORE_IMAGE_UPLOAD_BYTES + 1),
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "TOO_LARGE");
    // Too large without saying so: refused at the limit.
    let (status, body) = put(
        &state,
        &token,
        Some("image/png"),
        None,
        vec![0u8; MAX_LORE_IMAGE_UPLOAD_BYTES + 1],
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "TOO_LARGE");

    assert_eq!(row(&state, &token).await, (None, None), "not used up");
    let (status, body) = put(
        &state,
        &token,
        Some("image/png; charset=binary"),
        None,
        tiny_png_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

/// A live connection of `user` to `world` as its Game Master, with
/// `lore:write`.
async fn connect(conn: &mut PgConnection, user: Uuid, world: Uuid) -> Uuid {
    const REDIRECT: &str = "http://127.0.0.1:33418/callback";
    let resource = format!("{ORIGIN}/mcp");
    let now = Utc::now();
    let client = oauth::register_pg(
        conn,
        &Registration {
            client_name: Some("Claude".into()),
            redirect_uris: vec![REDIRECT.into()],
            ..Registration::default()
        },
    )
    .await
    .unwrap();
    let client = oauth::find_client_pg(conn, &client.client_id)
        .await
        .unwrap()
        .unwrap();
    let ask = AuthorizeRequest {
        response_type: Some("code".into()),
        client_id: Some(client.client_id.clone()),
        redirect_uri: Some(REDIRECT.into()),
        code_challenge: Some("x".repeat(43)),
        code_challenge_method: Some("S256".into()),
        scope: Some("world:read lore:write".into()),
        resource: Some(resource.clone()),
        ..AuthorizeRequest::default()
    };
    let id = oauth::begin_pg(conn, &client, &ask, &resource, now)
        .await
        .unwrap();
    let request = oauth::open_request_pg(conn, id, user, now)
        .await
        .unwrap()
        .unwrap();
    oauth::approve_pg(
        conn,
        &request,
        user,
        &[ApprovedWorld {
            world_id: world,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
        &request.scopes(),
        now,
    )
    .await
    .unwrap();
    sqlx::query_scalar!(
        "SELECT id FROM assistant_connections WHERE user_id = $1
         ORDER BY created_at DESC LIMIT 1",
        user,
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

/// Calls the `requestLoreImageUpload` tool as an assistant would.
async fn ask_as_assistant(grant: &McpGrant, entry: Uuid) -> Value {
    let schema = Schema::build(
        QueryRoot::default(),
        MutationRoot::default(),
        EmptySubscription,
    )
    .data(test_app_state())
    .finish();
    let surface = McpSurface::from_sdl(&schema.sdl()).unwrap();
    let tool = surface.tool("requestLoreImageUpload").expect("a tool");
    assert_eq!(tool.scope, "lore:write");
    assert!(
        tool.description
            .as_deref()
            .is_some_and(|d| d.contains("setLoreEntryImagery") && d.contains("curl -X PUT")),
        "the description tells the whole flow"
    );
    let arguments: Map<String, Value> =
        serde_json::from_value(json!({ "loreEntryId": entry })).unwrap();
    let request = build_request(tool, &arguments).unwrap();
    ThunderForgeExecutor::new(test_app_state(), schema)
        .with_switch(true)
        .with_origin(&format!("{ORIGIN}/"))
        .run(Call {
            grant,
            tool,
            arguments: &arguments,
            request,
        })
        .await
        .expect("issued")
}

#[tokio::test]
async fn an_assistant_asks_for_a_ticket_and_ending_its_connection_ends_it() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let entry = entry(&state, gm, world).await;
    let connection = {
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        connect(&mut conn, gm, world).await
    };
    let grant = McpGrant {
        connection_id: connection,
        user_id: gm,
        client_name: "Claude".into(),
        scopes: BTreeSet::from(["world:read".to_owned(), "lore:write".to_owned()]),
        worlds: vec![WorldGrant {
            world_id: world,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
    };

    let prefix = format!("{ORIGIN}/api{ROUTE_PREFIX}/");
    let token_of = |answer: &Value| {
        let url = answer["requestLoreImageUpload"]["url"].as_str().unwrap();
        assert!(url.starts_with(&prefix), "{url}");
        url[prefix.len()..].to_owned()
    };
    let first = token_of(&ask_as_assistant(&grant, entry).await);
    let second = token_of(&ask_as_assistant(&grant, entry).await);

    let (status, body) = put(&state, &first, Some("image/webp"), None, tiny_png_bytes()).await;
    // The bytes are a PNG whatever the header says: they are decoded, not
    // trusted.
    assert_eq!(status, StatusCode::CREATED, "{body}");

    sqlx::query!(
        "UPDATE assistant_connections SET revoked_at = now(), revoked_reason = 'person'
         WHERE id = $1",
        connection,
    )
    .execute(&state.pg)
    .await
    .unwrap();
    let (status, body) = put(&state, &second, Some("image/png"), None, tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::GONE);
    assert_eq!(body["code"], "TICKET_EXPIRED");
}
