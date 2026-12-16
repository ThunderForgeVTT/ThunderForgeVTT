//! Spec 107 T056: the endpoints, through HTTP, as a stock client meets them.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tower::ServiceExt as _;

use super::*;
use crate::mcp::grant::Perspective;
use crate::mcp::oauth::store::{ApprovedWorld, approve_pg, open_request_pg};
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

const ORIGIN: &str = "https://vtt.example";
const REDIRECT: &str = "http://127.0.0.1:33418/callback";
const VERIFIER: &str = "a-verifier-that-is-long-enough-to-be-a-real-one-0123456789";

fn app(on: bool) -> Router {
    // Sign-in's per-address limit would count every test's requests.
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: set once, to the same value, before these tests' requests.
    ONCE.call_once(|| unsafe { std::env::set_var("THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT", "1") });
    router(OAuth::new(test_app_state(), ORIGIN).with_switch(on))
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Option<String>, Vec<u8>) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let location = response
        .headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().to_owned());
    let body = to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap()
        .to_vec();
    (status, location, body)
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

fn form(uri: &str, body: String) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap()
}

fn json_post(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[tokio::test]
async fn the_metadata_documents_say_where_everything_is() {
    let app = app(true);
    let (status, _, body) = send(&app, get("/.well-known/oauth-authorization-server")).await;
    assert_eq!(status, StatusCode::OK);
    let doc: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["issuer"], ORIGIN);
    assert_eq!(doc["token_endpoint"], format!("{ORIGIN}/oauth/token"));
    assert_eq!(
        doc["code_challenge_methods_supported"],
        serde_json::json!(["S256"])
    );
    assert_eq!(
        doc["token_endpoint_auth_methods_supported"],
        serde_json::json!(["none"])
    );
    assert_eq!(doc["client_id_metadata_document_supported"], true);

    let (status, _, body) = send(&app, get("/.well-known/oauth-protected-resource")).await;
    assert_eq!(status, StatusCode::OK);
    let doc: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc["resource"], format!("{ORIGIN}/mcp"));
    assert_eq!(doc["authorization_servers"], serde_json::json!([ORIGIN]));
}

#[tokio::test]
async fn every_endpoint_answers_403_while_assistants_are_switched_off() {
    let app = app(false);
    for request in [
        get("/.well-known/oauth-authorization-server"),
        get("/.well-known/oauth-protected-resource"),
        json_post(
            "/oauth/register",
            serde_json::json!({ "redirect_uris": [REDIRECT] }),
        ),
        get("/oauth/authorize?client_id=x"),
        form(
            "/oauth/token",
            "grant_type=refresh_token&refresh_token=x&client_id=x".into(),
        ),
        form("/oauth/revoke", "token=x&client_id=x".into()),
    ] {
        let uri = request.uri().to_string();
        let (status, _, _) = send(&app, request).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
    }
}

#[tokio::test]
async fn a_client_registers_is_sent_to_consent_and_exchanges_its_code() {
    let app = app(true);
    let (status, _, body) = send(
        &app,
        json_post(
            "/oauth/register",
            serde_json::json!({ "client_name": "Claude", "redirect_uris": [REDIRECT], "token_endpoint_auth_method": "none" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let client_id = serde_json::from_slice::<Value>(&body).unwrap()["client_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let (status, _, _) = send(
        &app,
        json_post("/oauth/register", serde_json::json!({ "redirect_uris": [REDIRECT], "token_endpoint_auth_method": "client_secret_basic" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a confidential client");

    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes()));
    let authorize = format!(
        "/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&state=s1&code_challenge={challenge}\
         &code_challenge_method=S256&scope={}&resource={}",
        enc(&client_id),
        enc(REDIRECT),
        enc("world:read lore:write"),
        enc(&format!("{ORIGIN}/mcp")),
    );
    let (status, location, _) = send(&app, get(&authorize)).await;
    assert_eq!(status, StatusCode::FOUND);
    let location = location.unwrap();
    assert!(
        location.starts_with("/connect/assistant?request="),
        "{location}"
    );
    let request_id: uuid::Uuid = location.rsplit('=').next().unwrap().parse().unwrap();

    // A plain PKCE request goes back to the client with an error.
    let (status, location, _) = send(&app, get(&authorize.replace("S256", "plain"))).await;
    assert_eq!(status, StatusCode::FOUND);
    assert!(
        location
            .unwrap()
            .starts_with(&format!("{REDIRECT}?error=invalid_request"))
    );

    // The person approves (through GraphQL, in the app).
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world, gm, "Owner");
    let now = Utc::now();
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let request = open_request_pg(&mut conn, request_id, gm, now)
        .await
        .unwrap()
        .unwrap();
    let back = approve_pg(
        &mut conn,
        &request,
        gm,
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
    let code = url::Url::parse(&back)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned();

    let exchange = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={VERIFIER}",
        enc(&code),
        enc(REDIRECT),
        enc(&client_id)
    );
    let (status, _, body) = send(&app, form("/oauth/token", exchange.clone())).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let pair: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(pair["token_type"], "Bearer");
    assert_eq!(pair["expires_in"], 3600);
    assert_eq!(pair["scope"], "lore:write world:read");

    let (status, _, body) = send(&app, form("/oauth/token", exchange)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["error"],
        "invalid_grant"
    );

    // The reused code ended the connection, so its refresh token is dead.
    let refresh = format!(
        "grant_type=refresh_token&refresh_token={}&client_id={}",
        enc(pair["refresh_token"].as_str().unwrap()),
        enc(&client_id)
    );
    let (status, _, _) = send(&app, form("/oauth/token", refresh)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = send(
        &app,
        form(
            "/oauth/revoke",
            format!("token=whatever&client_id={}", enc(&client_id)),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "revocation always answers 200");
}

#[tokio::test]
async fn an_unknown_client_or_redirect_gets_a_page_not_a_redirect() {
    let app = app(true);
    let (status, location, _) = send(
        &app,
        get("/oauth/authorize?client_id=nobody&redirect_uri=https%3A%2F%2Fevil.example%2F"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(location.is_none());
}
