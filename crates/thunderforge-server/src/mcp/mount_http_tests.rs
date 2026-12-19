//! Spec 121 (G7): `/mcp` over HTTP, as a client drives it. ADR-121 says
//! every call is audited, refused or not; the calls refused before the
//! executor (a tool outside the grant, one that does not exist, arguments
//! the tool cannot take) used to leave no row.

use std::time::Duration;

use async_graphql::{EmptySubscription, Schema};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;
use uuid::Uuid;

use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::oauth::tokens::issue_access_token_pg;
use crate::test_support::pg::{insert_test_user, test_db};
use crate::test_support::test_app_state;

/// A `world:read` connection of a new person, and an access token for it.
async fn connection(conn: &mut sqlx::PgConnection) -> (Uuid, String) {
    let user = insert_test_user(&mut test_db());
    let client = sqlx::query_scalar!(
        "INSERT INTO assistant_clients (client_id, client_name, redirect_uris, registration)
         VALUES ($1, 'Audit test', $2, 'dynamic')
         RETURNING id",
        format!("test-{}", Uuid::new_v4()),
        &["http://localhost/cb".to_owned()][..],
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let id = sqlx::query_scalar!(
        "INSERT INTO assistant_connections
             (user_id, client_id, client_name, scopes, created_by, updated_by)
         VALUES ($1, $2, 'Audit test', $3, $1, $1)
         RETURNING id",
        user,
        client,
        &["world:read".to_owned()][..],
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let token = issue_access_token_pg(conn, id, chrono::Utc::now())
        .await
        .unwrap();
    (id, token)
}

/// One JSON-RPC message posted to `/mcp`; the answer to `id`, if it has
/// one, and the session the server named.
async fn post(
    router: &axum::Router,
    token: &str,
    session: Option<&str>,
    body: Value,
) -> (StatusCode, Option<String>, Option<Value>) {
    let mut request = Request::post("/mcp")
        .header("host", "localhost")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-06-18");
    if let Some(session) = session {
        request = request.header("mcp-session-id", session);
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let session = response
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let Some(id) = body.get("id").cloned() else {
        return (status, session, None);
    };
    // The answer comes as JSON or as server-sent events; read until it is
    // there, never waiting on a stream left open.
    let mut stream = response.into_body().into_data_stream();
    let mut text = String::new();
    let answer = tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(chunk) = stream.next().await {
            text.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
            let found = text
                .lines()
                .map(|line| line.strip_prefix("data:").unwrap_or(line).trim())
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find(|message| message.get("id") == Some(&id));
            if found.is_some() {
                return found;
            }
        }
        None
    })
    .await
    .expect("an answer within 20 seconds");
    (status, session, answer)
}

async fn refused_rows(conn: &mut sqlx::PgConnection, id: Uuid) -> Vec<(String, String)> {
    sqlx::query!(
        "SELECT tool, outcome FROM assistant_calls WHERE connection_id = $1 ORDER BY id",
        id,
    )
    .fetch_all(conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.tool, r.outcome))
    .collect()
}

#[tokio::test]
async fn a_call_outside_the_grant_leaves_a_refused_row() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (id, token) = connection(&mut conn).await;
    let schema = Schema::build(
        QueryRoot::default(),
        MutationRoot::default(),
        EmptySubscription,
    )
    .data(state.clone())
    .finish();
    let sdl = schema.sdl();
    let router = super::mount_with_switch(state, schema, &sdl, "http://localhost", true)
        .expect("mounts")
        .router;

    let (status, session, answer) = post(
        &router,
        &token,
        None,
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "audit-test", "version": "0" }
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer:?}");
    let session = session.expect("a session");
    let (status, _, _) = post(
        &router,
        &token,
        Some(&session),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;
    assert!(status.is_success(), "{status}");

    let long = "x".repeat(300);
    let calls = [
        // A removal, outside a `world:read` grant.
        (
            json!({ "name": "deleteLoreEntry", "arguments": { "worldId": Uuid::new_v4() } }),
            "unknown tool: deleteLoreEntry".to_owned(),
        ),
        // A tool that does not exist, with a long name.
        (
            json!({ "name": long, "arguments": {} }),
            format!("unknown tool: {long}"),
        ),
        // A granted tool, with an argument it does not take.
        (
            json!({ "name": "world", "arguments": { "id": Uuid::new_v4(), "colour": "red" } }),
            String::new(),
        ),
    ];
    for (n, (params, expected)) in calls.into_iter().enumerate() {
        let (status, _, answer) = post(
            &router,
            &token,
            Some(&session),
            json!({ "jsonrpc": "2.0", "id": n + 2, "method": "tools/call", "params": params }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let result = &answer.expect("an answer")["result"];
        assert_eq!(result["isError"], json!(true), "{result}");
        if !expected.is_empty() {
            assert_eq!(result["content"][0]["text"], json!(expected));
        }
    }

    let rows = refused_rows(&mut conn, id).await;
    assert_eq!(
        rows,
        vec![
            ("deleteLoreEntry".to_owned(), "refused".to_owned()),
            ("x".repeat(100), "refused".to_owned()),
            ("world".to_owned(), "refused".to_owned()),
        ],
        "each early refusal leaves one row"
    );
}
