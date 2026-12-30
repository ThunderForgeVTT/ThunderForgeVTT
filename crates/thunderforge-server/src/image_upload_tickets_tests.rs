//! Spec 110: a ticket works once, for 10 minutes, as the person who asked,
//! re-checked when it is used; every refusal is its own clear answer, and
//! only a stored image uses it up. Spec 111: the same ticket for an actor,
//! a world and a scene, each stored through the target's own upload.

use std::collections::BTreeSet;

use async_graphql::{EmptySubscription, Schema};
use axum::http::Request;
use chrono::Duration;
use serde_json::{Map, Value, json};
use tower::ServiceExt;

use super::*;
use crate::graphql::image_assets::{
    Asker, actor_images_for, request_actor_image_upload_impl, request_scene_image_upload_impl,
    request_world_image_upload_impl, scene_images_impl, set_scene_background_impl,
    world_images_for,
};
use crate::graphql::mutations_actors::{CreateActorInput, create_actor_impl};
use crate::graphql::mutations_lore::{CreateLoreEntryInput, create_lore_entry_impl};
use crate::graphql::mutations_lore_images::request_lore_image_upload_impl;
use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::executor::{Call, ThunderForgeExecutor};
use crate::mcp::grant::{McpGrant, Perspective, WorldGrant};
use crate::mcp::oauth::store::{ApprovedWorld, AuthorizeRequest, Registration};
use crate::mcp::oauth::store_pg as oauth;
use crate::mcp::tools::{McpSurface, build_request};
use crate::picture_references::depicted::{Asked, DepictedAs};
use crate::test_support::pg::{
    insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
    remove_test_world_member, test_db,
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

/// A location of the world's with one view, which has no picture yet.
async fn place_view(state: &AppState, owner: Uuid, world: Uuid) -> Uuid {
    let entry = entry(state, owner, world).await;
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = 'location' WHERE id = $1",
        entry
    )
    .execute(&state.pg)
    .await
    .unwrap();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    crate::picture_references::store::add_view(&mut conn, entry, "the gate", "Oak", owner)
        .await
        .unwrap()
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
        "SELECT used_at, asset_id FROM image_upload_tickets WHERE token_hash = $1",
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
        issue(
            &mut conn,
            gm,
            &Target::Lore { entry_id: entry },
            false,
            None,
            long_ago,
        )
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

/// Calls `tool` as an assistant would, checking its description tells the
/// whole flow.
async fn call_tool(grant: &McpGrant, name: &str, scope: &str, args: Value) -> Value {
    let schema = Schema::build(
        QueryRoot::default(),
        MutationRoot::default(),
        EmptySubscription,
    )
    .data(test_app_state())
    .finish();
    let surface = McpSurface::from_sdl(&schema.sdl()).unwrap();
    let tool = surface.tool(name).expect("a tool");
    assert_eq!(tool.scope, scope);
    assert!(
        tool.description
            .as_deref()
            .is_some_and(|d| d.contains("curl -X PUT")),
        "{name}'s description tells the whole flow"
    );
    let arguments: Map<String, Value> = serde_json::from_value(args).unwrap();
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

// --- Spec 111: actors, worlds and scenes ------------------------------------

fn asker(user: Uuid) -> Asker<'static> {
    Asker {
        user_id: user,
        is_admin: false,
        connection_id: None,
        origin: Some(ORIGIN),
    }
}

/// The ticket's secret, from its URL.
fn token_of(url: &str) -> String {
    let prefix = format!("{ORIGIN}/api{ROUTE_PREFIX}/");
    assert!(url.starts_with(&prefix), "{url}");
    url[prefix.len()..].to_owned()
}

async fn actor(state: &AppState, owner: Uuid, world: Uuid) -> Uuid {
    create_actor_impl(
        state,
        owner,
        false,
        CreateActorInput {
            world_id: world,
            label: "Ser Anwen".to_string(),
            is_npc: true,
            actor_type: None,
            game_system_id: None,
            description: None,
        },
    )
    .await
    .expect("the owner makes an actor")
    .id
}

#[tokio::test]
async fn an_actor_ticket_sets_the_role_and_replaces_it() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_scene(&mut db, world, gm);
    let actor = actor(&state, gm, world).await;

    let ticket = request_actor_image_upload_impl(&state, asker(gm), actor, "portrait".into())
        .await
        .expect("a ticket");
    assert_eq!(ticket.target_id, actor);
    assert_eq!(ticket.role.as_deref(), Some("portrait"));
    let token = token_of(&ticket.url);
    let (status, body) = put(&state, &token, Some("image/png"), None, tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["kind"], "actor");
    assert_eq!(body["actorId"], json!(actor));
    assert_eq!(body["role"], "portrait");
    let first: Uuid = body["assetId"].as_str().unwrap().parse().unwrap();
    assert_eq!(row(&state, &token).await.1, Some(first));

    let (status, _) = put(&state, &token, Some("image/png"), None, tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::GONE);

    // A second ticket for the role replaces the image.
    let again = request_actor_image_upload_impl(&state, asker(gm), actor, "portrait".into())
        .await
        .unwrap();
    let (status, body) = put(
        &state,
        &token_of(&again.url),
        Some("image/png"),
        None,
        tiny_png_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let images = actor_images_for(
        &state,
        crate::auth::viewer::Viewer::caller(gm, false),
        actor,
    )
    .await
    .unwrap();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].role, "portrait");
    assert_ne!(images[0].asset_id, first, "replaced");
}

#[tokio::test]
async fn an_actor_ticket_is_refused_for_an_unknown_role_and_checked_again_at_use() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    insert_test_scene(&mut db, world, owner);
    let actor = actor(&state, owner, world).await;

    let refused =
        request_actor_image_upload_impl(&state, asker(owner), actor, "background".into()).await;
    assert!(
        refused.is_err_and(|e| e.message.contains("unknown image role")),
        "an unknown role is refused at request"
    );

    let gm = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, gm, "GM");
    let ticket = request_actor_image_upload_impl(&state, asker(gm), actor, "token".into())
        .await
        .expect("a GM may");
    remove_test_world_member(&mut db, world, gm);
    let token = token_of(&ticket.url);
    let (status, body) = put(&state, &token, Some("image/png"), None, tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    assert_eq!(row(&state, &token).await, (None, None), "not used up");
}

#[tokio::test]
async fn a_world_ticket_sets_the_worlds_image_for_its_game_master_only() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, player, "Player");

    let refused =
        request_world_image_upload_impl(&state, asker(player), world, WorldImageRole::Icon).await;
    assert!(refused.is_err_and(|e| e.message.contains("Only the Game Master")));

    let ticket = request_world_image_upload_impl(&state, asker(gm), world, WorldImageRole::Icon)
        .await
        .expect("the GM may");
    let (status, body) = put(
        &state,
        &token_of(&ticket.url),
        Some("image/png"),
        None,
        tiny_png_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["kind"], "world");
    assert_eq!(body["role"], "icon");
    let images = world_images_for(&state, player, false, world)
        .await
        .unwrap();
    assert_eq!(
        images.icon.map(|i| i.id.to_string()),
        body["id"].as_str().map(str::to_owned)
    );
    assert!(images.header.is_none());
}

#[tokio::test]
async fn a_scene_ticket_stores_art_that_becomes_the_background() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);

    let ticket = request_scene_image_upload_impl(
        &state,
        asker(gm),
        scene,
        GraphQLCanvasImageAssetKind::Background,
    )
    .await
    .expect("a member may");
    assert_eq!(ticket.role.as_deref(), Some("background"));
    let (status, body) = put(
        &state,
        &token_of(&ticket.url),
        Some("image/png"),
        None,
        tiny_png_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["kind"], "scene");
    assert_eq!(body["sceneId"], json!(scene));
    let asset: Uuid = body["id"].as_str().unwrap().parse().unwrap();

    let before = scene_images_impl(&state, gm, false, scene).await.unwrap();
    assert!(before.iter().any(|i| i.id == asset && !i.background));
    let set = set_scene_background_impl(&state, gm, false, scene, asset, false)
        .await
        .expect("the GM sets it");
    assert!(set.background);
    let background = sqlx::query_scalar!(
        "SELECT background_asset_id FROM scenes WHERE scene_id = $1",
        scene
    )
    .fetch_one(&state.pg)
    .await
    .unwrap();
    assert_eq!(background, Some(asset));
}

#[tokio::test]
async fn spec_110s_path_takes_any_ticket() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let ticket = request_world_image_upload_impl(&state, asker(gm), world, WorldImageRole::Map)
        .await
        .unwrap();
    let response = router()
        .with_state(state.clone())
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("{LORE_ROUTE_PREFIX}/{}", token_of(&ticket.url)))
                .header(header::CONTENT_TYPE, "image/png")
                .body(Body::from(tiny_png_bytes()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
}

#[test]
fn an_assistant_asks_for_actor_world_and_scene_tickets() {
    crate::image_generation::tests::with(
        crate::image_generation::tests::REFERENCES_ON,
        assistant_tickets,
    );
}

async fn assistant_tickets() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let actor = actor(&state, gm, world).await;
    let connection = {
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        connect(&mut conn, gm, world).await
    };
    let grant = McpGrant {
        connection_id: connection,
        user_id: gm,
        client_name: "Claude".into(),
        scopes: BTreeSet::from([
            "world:read".to_owned(),
            "characters:write".to_owned(),
            "lore:write".to_owned(),
            "scenery:write".to_owned(),
        ]),
        worlds: vec![WorldGrant {
            world_id: world,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
    };
    let view = place_view(&state, gm, world).await;
    for (name, scope, args) in [
        (
            "requestPlaceViewUpload",
            "lore:write",
            json!({ "viewId": view }),
        ),
        (
            "requestActorSheetUpload",
            "characters:write",
            json!({ "actorId": actor, "subject": "a bandit", "depictedAs": "MAN" }),
        ),
        (
            "requestActorImageUpload",
            "characters:write",
            json!({ "actorId": actor, "role": "token" }),
        ),
        (
            "requestWorldImageUpload",
            "scenery:write",
            json!({ "worldId": world, "role": "HEADER" }),
        ),
        (
            "requestSceneImageUpload",
            "scenery:write",
            json!({ "sceneId": scene }),
        ),
    ] {
        let answer = call_tool(&grant, name, scope, args).await;
        let url = answer[name]["url"].as_str().expect("a url");
        let (status, body) = put(
            &state,
            &token_of(url),
            Some("image/png"),
            None,
            tiny_png_bytes(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{name}: {body}");
    }
}

#[tokio::test]
async fn world_and_scene_tickets_are_checked_again_at_use() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let scene = insert_test_scene(&mut db, world, owner);
    let gm = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, gm, "GM");

    let world_ticket =
        request_world_image_upload_impl(&state, asker(gm), world, WorldImageRole::Header)
            .await
            .expect("a GM may");
    let scene_ticket = request_scene_image_upload_impl(
        &state,
        asker(gm),
        scene,
        GraphQLCanvasImageAssetKind::Pasted,
    )
    .await
    .expect("a member may");
    remove_test_world_member(&mut db, world, gm);

    for url in [&world_ticket.url, &scene_ticket.url] {
        let token = token_of(url);
        let (status, body) = put(&state, &token, Some("image/png"), None, tiny_png_bytes()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(row(&state, &token).await, (None, None), "not used up");
    }
}

#[tokio::test]
async fn a_ticket_whose_target_is_gone_stores_nothing() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let ticket = request_scene_image_upload_impl(
        &state,
        asker(gm),
        scene,
        GraphQLCanvasImageAssetKind::Background,
    )
    .await
    .unwrap();
    sqlx::query!("DELETE FROM scenes WHERE scene_id = $1", scene)
        .execute(&state.pg)
        .await
        .unwrap();
    let (status, body) = put(
        &state,
        &token_of(&ticket.url),
        Some("image/png"),
        None,
        tiny_png_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

/// Spec 129: a sheet's ticket passes the checks a portrait's does, keeps the
/// short description, and stores a picture with no generation record.
#[test]
fn a_sheet_is_uploaded_like_a_portrait() {
    use crate::graphql::image_assets::request_actor_sheet_upload_impl;
    use crate::image_generation::tests::{code, person, with};

    with(crate::image_generation::tests::REFERENCES_ON, || async {
        let state = test_app_state();
        let mut db = test_db();
        let gm = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, gm);
        insert_test_scene(&mut db, world, gm);
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world, player, "Player");
        let actor = actor(&state, gm, world).await;
        let man = Asked {
            depicted_as: Some(DepictedAs::Man),
            words: None,
        };
        let ask = async |user: Uuid, subject: &str| {
            let who = person(user);
            request_actor_sheet_upload_impl(&state, &who, Some(ORIGIN), actor, subject, &man).await
        };

        assert_eq!(
            code(&ask(player, "a bandit").await.unwrap_err()),
            "FORBIDDEN"
        );
        for bad in [" ".to_owned(), "x".repeat(121)] {
            assert_eq!(code(&ask(gm, &bad).await.unwrap_err()), "BAD_INPUT");
        }

        let ticket = token_of(&ask(gm, " a bandit ").await.expect("a ticket").url);
        // Refused bytes give the ticket back.
        let (status, body) = put(
            &state,
            &ticket,
            Some("image/png"),
            None,
            b"not a picture".to_vec(),
        )
        .await;
        assert!(status.is_client_error(), "{status} {body}");
        assert_eq!(row(&state, &ticket).await, (None, None));
        let (status, _) = put(&state, &ticket, Some("text/plain"), None, vec![1]).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

        let (status, body) = put(&state, &ticket, Some("image/png"), None, tiny_png_bytes()).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["kind"], "actorSheet");
        assert_eq!(body["version"], 1);
        let version: Uuid = body["id"].as_str().unwrap().parse().unwrap();
        assert_eq!(row(&state, &ticket).await.1, Some(version));
        let stored = sqlx::query!(
            r#"SELECT s.subject, s.depicted_as, v.words,
                          (SELECT count(*) FROM image_generation_jobs j
                           WHERE j.asset_id = v.id) AS "records!"
                   FROM actor_reference_sheets s
                   JOIN picture_reference_versions v ON v.id = s.current_version_id
                   WHERE s.actor_id = $1"#,
            actor
        )
        .fetch_one(&state.pg)
        .await
        .unwrap();
        assert_eq!(stored.subject, "a bandit");
        assert_eq!(stored.depicted_as.as_deref(), Some("man"));
        assert_eq!(stored.words, None);
        assert_eq!(stored.records, 0);

        // Someone whose right ended after the ticket was issued.
        sqlx::query!(
            "INSERT INTO world_actor_permissions (id, actor_id, user_id, level)
                 VALUES ($1, $2, $3, 'Editor')",
            Uuid::now_v7(),
            actor,
            player
        )
        .execute(&state.pg)
        .await
        .unwrap();
        let late = token_of(&ask(player, "a bandit").await.expect("a ticket").url);
        sqlx::query!(
            "DELETE FROM world_actor_permissions WHERE actor_id = $1 AND user_id = $2",
            actor,
            player
        )
        .execute(&state.pg)
        .await
        .unwrap();
        let (status, body) = put(&state, &late, Some("image/png"), None, tiny_png_bytes()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    });
}

/// Spec 129: a view's ticket is for whoever may edit the location, checked
/// again at use; the picture leaves the view's words alone.
#[test]
fn a_view_is_uploaded_by_whoever_may_edit_the_location() {
    use crate::graphql::image_assets::request_place_view_upload_impl as ask;
    use crate::image_generation::tests::{code, person, with};

    with(crate::image_generation::tests::REFERENCES_ON, || async {
        let state = test_app_state();
        let mut db = test_db();
        let gm = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, gm);
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world, player, "Player");
        let view = place_view(&state, gm, world).await;

        let theirs = ask(&state, &person(player), Some(ORIGIN), view)
            .await
            .unwrap_err();
        let absent = ask(&state, &person(gm), Some(ORIGIN), Uuid::now_v7())
            .await
            .unwrap_err();
        assert_eq!(code(&theirs), "FORBIDDEN");
        assert_eq!(theirs.message, absent.message);

        let url = async || {
            let ticket = ask(&state, &person(gm), Some(ORIGIN), view).await;
            token_of(&ticket.expect("a ticket").url)
        };
        let (first, late) = (url().await, url().await);
        let png = Some("image/png");
        let (status, body) = put(&state, &first, png, None, tiny_png_bytes()).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["kind"], "placeView");
        assert_eq!(body["viewId"], json!(view));
        let words = sqlx::query_scalar!("SELECT words FROM lore_place_views WHERE id = $1", view)
            .fetch_one(&state.pg)
            .await
            .unwrap();
        assert_eq!(words, "Oak");

        // No longer a location by the time the second is used.
        sqlx::query!(
            "UPDATE world_lore_entries SET kind = NULL WHERE world_id = $1",
            world
        )
        .execute(&state.pg)
        .await
        .unwrap();
        let (status, body) = put(&state, &late, png, None, tiny_png_bytes()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    });
}
