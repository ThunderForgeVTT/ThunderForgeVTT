//! Spec 107 T056: the authorisation server's rules (contracts/oauth.md),
//! below HTTP.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{Duration, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::*;
use crate::mcp::grant::Perspective;
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

const RESOURCE: &str = "https://vtt.example/mcp";
const REDIRECT: &str = "http://127.0.0.1:33418/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk-and-some-more";

fn challenge() -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes()))
}

async fn client(conn: &mut sqlx::PgConnection) -> AssistantClient {
    let registered = register_pg(
        conn,
        &Registration {
            client_name: Some("Claude".into()),
            redirect_uris: vec![REDIRECT.into()],
            ..Registration::default()
        },
    )
    .await
    .expect("registers");
    find_client_pg(conn, &registered.client_id)
        .await
        .unwrap()
        .unwrap()
}

fn asking(client: &AssistantClient) -> AuthorizeRequest {
    AuthorizeRequest {
        response_type: Some("code".into()),
        client_id: Some(client.client_id.clone()),
        redirect_uri: Some(REDIRECT.into()),
        state: Some("xyz".into()),
        code_challenge: Some(challenge()),
        code_challenge_method: Some("S256".into()),
        scope: Some("world:read lore:write".into()),
        resource: Some(RESOURCE.into()),
    }
}

/// A person who runs a world approves `client`; the code from the redirect.
async fn approved_code(conn: &mut sqlx::PgConnection, client: &AssistantClient) -> (Uuid, String) {
    let now = Utc::now();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world, gm, "Owner");
    let id = begin_pg(conn, client, &asking(client), RESOURCE, now)
        .await
        .expect("opens");
    let request = open_request_pg(conn, id, gm, now)
        .await
        .unwrap()
        .expect("open");
    let url = approve_pg(
        conn,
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
    let url = url::Url::parse(&url).unwrap();
    assert!(url.as_str().starts_with(REDIRECT));
    let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(pairs["state"], "xyz");
    (gm, pairs["code"].clone())
}

async fn revoked(conn: &mut sqlx::PgConnection, connection: Uuid) -> Option<String> {
    sqlx::query_scalar!(
        "SELECT revoked_reason FROM assistant_connections WHERE id = $1",
        connection,
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

#[test]
fn redirects_are_https_loopback_or_a_private_scheme_never_a_wildcard() {
    for ok in [
        "https://app.example/cb",
        "http://localhost:8080/cb",
        "http://127.0.0.1/cb",
        "com.example.app:/cb",
    ] {
        assert!(check_redirect(ok).is_ok(), "{ok}");
    }
    for bad in [
        "http://evil.example/cb",
        "https://*.example/cb",
        "https://app.example/cb#frag",
        "javascript:alert(1)",
        "nope",
    ] {
        assert!(check_redirect(bad).is_err(), "{bad}");
    }
}

/// RFC 8252 §7.3: a loopback redirect matches on any port. Claude Code
/// registers `http://localhost/callback` and returns to a port it picked.
#[test]
fn a_loopback_redirect_matches_any_port_and_nothing_else_loosens() {
    for (registered, requested) in [
        (
            "http://localhost/callback",
            "http://localhost:52578/callback",
        ),
        (
            "http://127.0.0.1/callback",
            "http://127.0.0.1:4000/callback",
        ),
        ("http://localhost:3000/cb", "http://localhost:3001/cb"),
        ("https://app.example/cb", "https://app.example/cb"),
    ] {
        assert!(
            redirect_matches(registered, requested),
            "{registered} ~ {requested}"
        );
    }
    for (registered, requested) in [
        (
            "http://localhost/callback",
            "http://127.0.0.1:52578/callback",
        ),
        ("http://localhost/callback", "http://localhost:52578/other"),
        (
            "http://localhost/callback",
            "http://localhost:52578/callback?x=1",
        ),
        (
            "http://localhost/callback",
            "http://evil.example:52578/callback",
        ),
        ("https://app.example/cb", "https://app.example:8443/cb"),
        ("https://app.example/cb", "https://app.example/cb2"),
    ] {
        assert!(
            !redirect_matches(registered, requested),
            "{registered} !~ {requested}"
        );
    }
}

#[tokio::test]
async fn registration_refuses_confidential_clients_and_bad_redirects() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let confidential = Registration {
        redirect_uris: vec![REDIRECT.into()],
        token_endpoint_auth_method: Some("client_secret_basic".into()),
        ..Registration::default()
    };
    assert!(register_pg(&mut conn, &confidential).await.is_err());
    let wildcard = Registration {
        redirect_uris: vec!["https://*.example/cb".into()],
        ..Registration::default()
    };
    assert!(register_pg(&mut conn, &wildcard).await.is_err());
    assert!(
        register_pg(&mut conn, &Registration::default())
            .await
            .is_err(),
        "no redirect"
    );
    let implicit = Registration {
        redirect_uris: vec![REDIRECT.into()],
        response_types: vec!["token".into()],
        ..Registration::default()
    };
    assert!(register_pg(&mut conn, &implicit).await.is_err());
}

#[tokio::test]
async fn authorise_refuses_plain_pkce_a_wrong_resource_and_a_strange_redirect() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let client = client(&mut conn).await;
    let now = Utc::now();

    let plain = AuthorizeRequest {
        code_challenge_method: Some("plain".into()),
        ..asking(&client)
    };
    assert!(matches!(
        begin_pg(&mut conn, &client, &plain, RESOURCE, now).await,
        Err(AuthorizeError::Redirect {
            error: "invalid_request",
            ..
        })
    ));

    let elsewhere = AuthorizeRequest {
        resource: Some("https://other.example/mcp".into()),
        ..asking(&client)
    };
    assert!(matches!(
        begin_pg(&mut conn, &client, &elsewhere, RESOURCE, now).await,
        Err(AuthorizeError::Redirect {
            error: "invalid_target",
            ..
        })
    ));

    // A redirect it did not register is never trusted, not even with an error.
    let strange = AuthorizeRequest {
        redirect_uri: Some("http://127.0.0.1:1/other".into()),
        ..asking(&client)
    };
    assert!(matches!(
        begin_pg(&mut conn, &client, &strange, RESOURCE, now).await,
        Err(AuthorizeError::Page(_))
    ));

    let unknown_scope = AuthorizeRequest {
        scope: Some("world:delete".into()),
        ..asking(&client)
    };
    assert!(matches!(
        begin_pg(&mut conn, &client, &unknown_scope, RESOURCE, now).await,
        Err(AuthorizeError::Redirect {
            error: "invalid_scope",
            ..
        })
    ));
}

#[tokio::test]
async fn a_consent_request_is_answered_once_by_one_person_before_it_expires() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let client = client(&mut conn).await;
    let now = Utc::now();
    let mut db = test_db();
    let (alice, bob) = (insert_test_user(&mut db), insert_test_user(&mut db));
    let id = begin_pg(&mut conn, &client, &asking(&client), RESOURCE, now)
        .await
        .unwrap();
    assert!(
        open_request_pg(&mut conn, id, alice, now)
            .await
            .unwrap()
            .is_some(),
        "the first opener"
    );
    assert!(
        open_request_pg(&mut conn, id, bob, now)
            .await
            .unwrap()
            .is_none(),
        "not someone else's"
    );
    assert!(
        open_request_pg(&mut conn, id, alice, now + CONSENT_LIFETIME)
            .await
            .unwrap()
            .is_none(),
        "expired"
    );
    let request = open_request_pg(&mut conn, id, alice, now)
        .await
        .unwrap()
        .unwrap();
    let back = decline_pg(&mut conn, &request, now).await.unwrap();
    assert!(
        back.contains("error=access_denied") && back.contains("state=xyz"),
        "{back}"
    );
    assert!(
        open_request_pg(&mut conn, id, alice, now)
            .await
            .unwrap()
            .is_none(),
        "decided"
    );
}

#[tokio::test]
async fn a_code_is_used_once_and_a_second_use_ends_the_connection() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let client = client(&mut conn).await;
    let (_, code) = approved_code(&mut conn, &client).await;
    let now = Utc::now();

    let wrong_verifier = exchange_code(
        &mut conn,
        &code,
        REDIRECT,
        &client.client_id,
        "not-the-verifier",
        now,
    )
    .await;
    assert_eq!(wrong_verifier.unwrap_err().error, "invalid_grant");
    let wrong_redirect = exchange_code(
        &mut conn,
        &code,
        "http://127.0.0.1:33418/other",
        &client.client_id,
        VERIFIER,
        now,
    )
    .await;
    assert_eq!(wrong_redirect.unwrap_err().error, "invalid_grant");

    let (connection, pair) =
        exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now)
            .await
            .expect("exchanges");
    assert_eq!(pair.token_type, "Bearer");
    assert_eq!(pair.scope, "lore:write world:read");
    assert!(
        super::super::tokens::grant_for_access_token(&mut conn, &pair.access_token, now)
            .await
            .unwrap()
            .is_some()
    );

    assert!(
        exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now)
            .await
            .is_err()
    );
    assert_eq!(
        revoked(&mut conn, connection).await.as_deref(),
        Some("reuse_detected")
    );
    assert!(
        super::super::tokens::grant_for_access_token(&mut conn, &pair.access_token, now)
            .await
            .unwrap()
            .is_none(),
        "the access token the code gave is dead too"
    );
}

#[tokio::test]
async fn an_expired_code_is_refused() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let client = client(&mut conn).await;
    let (_, code) = approved_code(&mut conn, &client).await;
    let late = Utc::now() + CODE_LIFETIME + Duration::seconds(1);
    assert!(
        exchange_code(
            &mut conn,
            &code,
            REDIRECT,
            &client.client_id,
            VERIFIER,
            late
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn a_refresh_rotates_reuse_ends_the_connection_and_scopes_never_widen() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let client = client(&mut conn).await;
    let (_, code) = approved_code(&mut conn, &client).await;
    let now = Utc::now();
    let (connection, first) =
        exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now)
            .await
            .unwrap();

    let wider = refresh(
        &mut conn,
        &first.refresh_token,
        &client.client_id,
        Some("world:read lore:write items:write"),
        now,
    )
    .await;
    assert_eq!(wider.unwrap_err().error, "invalid_scope");

    let (_, second) = refresh(
        &mut conn,
        &first.refresh_token,
        &client.client_id,
        None,
        now,
    )
    .await
    .expect("rotates");
    assert_ne!(second.refresh_token, first.refresh_token);
    assert_eq!(second.scope, first.scope);
    assert!(revoked(&mut conn, connection).await.is_none());

    assert!(
        refresh(
            &mut conn,
            &first.refresh_token,
            &client.client_id,
            None,
            now
        )
        .await
        .is_err(),
        "a replaced token"
    );
    assert_eq!(
        revoked(&mut conn, connection).await.as_deref(),
        Some("reuse_detected")
    );
    assert!(
        refresh(
            &mut conn,
            &second.refresh_token,
            &client.client_id,
            None,
            now
        )
        .await
        .is_err(),
        "the connection has ended"
    );
}

#[tokio::test]
async fn a_refresh_token_belongs_to_its_client() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let client_a = client(&mut conn).await;
    let client_b = client(&mut conn).await;
    let (_, code) = approved_code(&mut conn, &client_a).await;
    let now = Utc::now();
    let (_, pair) = exchange_code(
        &mut conn,
        &code,
        REDIRECT,
        &client_a.client_id,
        VERIFIER,
        now,
    )
    .await
    .unwrap();
    assert!(
        refresh(
            &mut conn,
            &pair.refresh_token,
            &client_b.client_id,
            None,
            now
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn revoking_a_refresh_token_ends_the_connection_and_an_access_token_only_itself() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let client = client(&mut conn).await;
    let now = Utc::now();
    let (_, code) = approved_code(&mut conn, &client).await;
    let (connection, pair) =
        exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now)
            .await
            .unwrap();

    revoke(&mut conn, &pair.access_token, &client.client_id, now)
        .await
        .unwrap();
    assert!(
        super::super::tokens::grant_for_access_token(&mut conn, &pair.access_token, now)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        revoked(&mut conn, connection).await.is_none(),
        "only the token"
    );

    revoke(&mut conn, "never-issued", &client.client_id, now)
        .await
        .unwrap();
    revoke(&mut conn, &pair.refresh_token, &client.client_id, now)
        .await
        .unwrap();
    assert_eq!(
        revoked(&mut conn, connection).await.as_deref(),
        Some("person")
    );
}

#[tokio::test]
async fn an_idle_connection_cannot_refresh() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let client = client(&mut conn).await;
    let now = Utc::now();
    let (_, code) = approved_code(&mut conn, &client).await;
    let (connection, pair) =
        exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now)
            .await
            .unwrap();
    let later = now + crate::mcp::grant::IDLE_LIMIT + Duration::days(1);
    assert!(
        refresh(
            &mut conn,
            &pair.refresh_token,
            &client.client_id,
            None,
            later
        )
        .await
        .is_err()
    );
    assert_eq!(
        revoked(&mut conn, connection).await.as_deref(),
        Some("idle")
    );
}

/// Spec 124 (R8, T008): a used code or a replaced refresh token presented by
/// another client is refused, and does not end the person's connection.
/// Only the client it was issued to can trip the reuse alarm.
#[tokio::test]
async fn another_client_cannot_end_a_connection_by_replaying_its_code_or_token() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("db");
    let client_a = client(&mut conn).await;
    let client_b = client(&mut conn).await;
    let (_, code) = approved_code(&mut conn, &client_a).await;
    let now = Utc::now();
    let (connection, first) = exchange_code(
        &mut conn,
        &code,
        REDIRECT,
        &client_a.client_id,
        VERIFIER,
        now,
    )
    .await
    .unwrap();

    let replayed = exchange_code(
        &mut conn,
        &code,
        REDIRECT,
        &client_b.client_id,
        VERIFIER,
        now,
    )
    .await;
    assert_eq!(replayed.unwrap_err().error, "invalid_grant");
    assert_eq!(
        revoked(&mut conn, connection).await,
        None,
        "another client's replay of the code ended the connection"
    );

    let (_, second) = refresh(
        &mut conn,
        &first.refresh_token,
        &client_a.client_id,
        None,
        now,
    )
    .await
    .expect("rotates");
    let replayed = refresh(
        &mut conn,
        &first.refresh_token,
        &client_b.client_id,
        None,
        now,
    )
    .await;
    assert_eq!(replayed.unwrap_err().error, "invalid_grant");
    assert_eq!(
        revoked(&mut conn, connection).await,
        None,
        "another client's replay of a replaced token ended the connection"
    );
    // The connection still works for its own client.
    refresh(
        &mut conn,
        &second.refresh_token,
        &client_a.client_id,
        None,
        now,
    )
    .await
    .expect("still live");
}
