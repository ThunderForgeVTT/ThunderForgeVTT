//! Spec 124 US1 (T005–T007): an assistant's connection, once ended, is
//! refused at the `/mcp` door within a second, on this process and on every
//! other; and a connection's calls and usage are its person's alone.

use std::time::{Duration, Instant};

use async_graphql::{EmptyMutation, EmptySubscription, Object, Request, Schema};
use axum::body::Body;
use axum::http::StatusCode;
use base64::Engine as _;
use chrono::Utc;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use tower::ServiceExt as _;
use uuid::Uuid;

use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::assistants::{AssistantConnection, my_connections};
use crate::mcp::grant::Perspective;
use crate::mcp::oauth::bearer::{Bearer, require_grant};
use crate::mcp::oauth::store::{ApprovedWorld, AuthorizeRequest, Registration, TokenPair};
use crate::mcp::oauth::store_pg;
use crate::state::AppState;
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

const RESOURCE: &str = "https://vtt.example/mcp";
const REDIRECT: &str = "http://127.0.0.1:33418/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk-and-some-more";

/// The `/mcp` door alone, in front of a handler that answers 200 with how
/// many worlds the grant it let through reaches.
fn door(state: AppState) -> axum::Router {
    let bearer = Bearer::with_switch(state, "https://vtt.example", true);
    axum::Router::new()
        .route(
            "/mcp",
            axum::routing::post(
                |axum::Extension(grant): axum::Extension<crate::mcp::grant::McpGrant>| async move {
                    grant.worlds.len().to_string()
                },
            ),
        )
        .layer(axum::middleware::from_fn_with_state(bearer, require_grant))
}

/// The door's answer, and the worlds the grant it let through reaches.
async fn enter(door: &axum::Router, token: &str) -> (StatusCode, String) {
    let response = door
        .clone()
        .oneshot(
            axum::http::Request::post("/mcp")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

async fn knock(door: &axum::Router, token: &str) -> StatusCode {
    enter(door, token).await.0
}

/// Knocks until refused (or, for a connection that only lost its world,
/// until the grant reaches no world), for at most a second; whether it was.
async fn refused_within_a_second(door: &axum::Router, token: &str) -> bool {
    let until = Instant::now() + Duration::from_secs(1);
    loop {
        let (status, worlds) = enter(door, token).await;
        if status == StatusCode::UNAUTHORIZED || worlds == "0" {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The process's listener, as the server runs it: the world-event wake and
/// the endings of assistant connections, on one connection. Returns once it
/// is connected (its connect wakes the delivery loop once).
async fn listen(state: &AppState) -> crate::network::listener::Delivery {
    let metrics = std::sync::Arc::new(thunderforge_pg::DeliveryMetrics::default());
    let delivery = crate::network::listener::start_delivery(
        state.pg.clone(),
        state.world_events.clone(),
        metrics.clone(),
        thunderforge_pg::DeliveryConfig::default(),
        Some((*state.pg.connect_options()).clone()),
        state.assistant_grants.clone(),
    );
    let until = Instant::now() + Duration::from_secs(10);
    while metrics.wakes.load(std::sync::atomic::Ordering::Relaxed) < 1 {
        assert!(Instant::now() < until, "the listener never connected");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    delivery
}

struct Connected {
    user: Uuid,
    world: Uuid,
    connection: Uuid,
    client_id: String,
    pair: TokenPair,
}

/// `user` connects an assistant to a world they run, as the OAuth flow does.
async fn connected(conn: &mut PgConnection) -> Connected {
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    insert_test_world_member(&mut db, world, user, "Owner");
    let now = Utc::now();
    let registered = store_pg::register_pg(
        conn,
        &Registration {
            client_name: Some("Claude".into()),
            redirect_uris: vec![REDIRECT.into()],
            ..Registration::default()
        },
    )
    .await
    .unwrap();
    let client = store_pg::find_client_pg(conn, &registered.client_id)
        .await
        .unwrap()
        .unwrap();
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(VERIFIER.as_bytes()));
    let ask = AuthorizeRequest {
        response_type: Some("code".into()),
        client_id: Some(client.client_id.clone()),
        redirect_uri: Some(REDIRECT.into()),
        state: Some("s".into()),
        code_challenge: Some(challenge),
        code_challenge_method: Some("S256".into()),
        scope: Some("world:read".into()),
        resource: Some(RESOURCE.into()),
    };
    let id = store_pg::begin_pg(conn, &client, &ask, RESOURCE, now)
        .await
        .unwrap();
    let request = store_pg::open_request_pg(conn, id, user, now)
        .await
        .unwrap()
        .unwrap();
    let url = store_pg::approve_pg(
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
    let url = url::Url::parse(&url).unwrap();
    let code = url
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned();
    let (connection, pair) =
        store_pg::exchange_code(conn, &code, REDIRECT, &client.client_id, VERIFIER, now)
            .await
            .unwrap();
    Connected {
        user,
        world,
        connection,
        client_id: client.client_id,
        pair,
    }
}

fn signed_in(user_id: Uuid) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "User".to_string(),
        disabled: false,
    }
}

fn app_schema(
    state: &AppState,
) -> Schema<crate::graphql::QueryRoot, crate::graphql::MutationRoot, crate::graphql::SubscriptionRoot>
{
    Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state.clone())
    .finish()
}

/// Each way a connection ends.
#[derive(Debug, Clone, Copy)]
enum Ending {
    RevokedOnConnections,
    OAuthRevoke,
    PasswordChanged,
    SignedOutEverywhere,
    AccountDeleted,
    LeftTheWorld,
}

async fn end(state: &AppState, c: &Connected, how: Ending) {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    match how {
        Ending::RevokedOnConnections => {
            let done = app_schema(state)
                .execute(
                    Request::new(format!(
                        r#"mutation {{ revokeAssistantConnection(id: "{}") }}"#,
                        c.connection
                    ))
                    .data(signed_in(c.user)),
                )
                .await;
            assert!(done.errors.is_empty(), "{:?}", done.errors);
        }
        Ending::OAuthRevoke => {
            store_pg::revoke(&mut conn, &c.pair.refresh_token, &c.client_id, Utc::now())
                .await
                .unwrap();
        }
        Ending::PasswordChanged => {
            let mut tx = sqlx::Connection::begin(&mut *conn).await.unwrap();
            crate::mcp::ending::revoke_all(&mut tx, c.user, "password_changed", Utc::now())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        Ending::SignedOutEverywhere => {
            drop(conn);
            crate::auth::session_registry::end_all_sessions(state, c.user)
                .await
                .unwrap();
        }
        Ending::AccountDeleted => {
            drop(conn);
            crate::users::delete_user_data_owned(state, c.user)
                .await
                .unwrap();
        }
        Ending::LeftTheWorld => {
            crate::mcp::ending::forget_world(&mut conn, c.user, c.world)
                .await
                .unwrap();
        }
    }
}

// ── T005 (R1): ended, then refused within the second, on this process ──

#[tokio::test]
async fn every_ending_is_refused_at_the_door_within_a_second() {
    let state = test_app_state();
    let _listening = listen(&state).await;
    let door = door(state.clone());
    for how in [
        Ending::RevokedOnConnections,
        Ending::OAuthRevoke,
        Ending::PasswordChanged,
        Ending::SignedOutEverywhere,
        Ending::AccountDeleted,
        Ending::LeftTheWorld,
    ] {
        let c = {
            let mut conn = crate::db::acquire(&state.pg).await.unwrap();
            connected(&mut conn).await
        };
        assert_eq!(
            enter(&door, &c.pair.access_token).await,
            (StatusCode::OK, "1".to_owned()),
            "{how:?}: live before, reaching its world"
        );
        end(&state, &c, how).await;
        assert!(
            refused_within_a_second(&door, &c.pair.access_token).await,
            "{how:?}: the cached grant outlived the ending"
        );
    }
}

// ── T006 (R1): and on another process ──────────────────────────────────

#[tokio::test]
async fn an_ending_on_one_process_is_refused_on_another_within_a_second() {
    let here = test_app_state();
    let there = test_app_state();
    let _listening = listen(&there).await;
    let door_there = door(there.clone());
    let c = {
        let mut conn = crate::db::acquire(&here.pg).await.unwrap();
        connected(&mut conn).await
    };
    assert_eq!(
        knock(&door_there, &c.pair.access_token).await,
        StatusCode::OK
    );
    end(&here, &c, Ending::RevokedOnConnections).await;
    assert!(
        refused_within_a_second(&door_there, &c.pair.access_token).await,
        "the other process kept trusting its cached grant"
    );
}

// ── T007 (R9): a connection's calls and usage are its person's ─────────

struct Holder(AssistantConnection);

#[Object]
impl Holder {
    async fn connection(&self) -> AssistantConnection {
        self.0.clone()
    }
}

#[tokio::test]
async fn a_connections_calls_and_usage_show_nothing_to_anyone_else() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let c = connected(&mut conn).await;
    crate::mcp::audit::record_call(
        &mut conn,
        &crate::mcp::audit::CallRecord {
            connection_id: c.connection,
            tool: "world",
            outcome: crate::mcp::audit::Outcome::Ok,
            duration_ms: 3,
            bytes_in: 10,
            bytes_out: 10,
        },
    )
    .await
    .unwrap();
    let theirs = my_connections(&mut conn, c.user)
        .await
        .unwrap()
        .into_iter()
        .find(|x| x.id == c.connection)
        .unwrap();
    let stranger = insert_test_user(&mut test_db());
    drop(conn);
    let schema = Schema::build(Holder(theirs), EmptyMutation, EmptySubscription)
        .data(state.clone())
        .finish();
    let query = "{ connection { recentCalls { calls { tool } } usage { contentWrites } } }";
    let owner = schema
        .execute(Request::new(query).data(signed_in(c.user)))
        .await;
    assert!(owner.errors.is_empty(), "{:?}", owner.errors);
    let owner = owner.data.into_json().unwrap();
    assert_eq!(
        owner["connection"]["recentCalls"]["calls"][0]["tool"],
        "world"
    );

    let other = schema
        .execute(Request::new(query).data(signed_in(stranger)))
        .await;
    let other = other.data.into_json().unwrap();
    assert_eq!(
        other["connection"]["recentCalls"]["calls"],
        serde_json::json!([]),
        "a stranger sees no calls"
    );
}
