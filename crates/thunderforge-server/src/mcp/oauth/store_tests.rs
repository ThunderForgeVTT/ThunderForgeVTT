//! Spec 107 T056: the authorisation server's rules (contracts/oauth.md),
//! below HTTP.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{Duration, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::*;
use crate::mcp::grant::Perspective;
use crate::schema::assistant_connections;
use crate::test_support::{
    insert_test_user, insert_test_world, insert_test_world_member, try_test_connection,
};

const RESOURCE: &str = "https://vtt.example/mcp";
const REDIRECT: &str = "http://127.0.0.1:33418/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk-and-some-more";

fn challenge() -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes()))
}

fn client(conn: &mut PgConnection) -> AssistantClient {
    let registered = register(
        conn,
        &Registration {
            client_name: Some("Claude".into()),
            redirect_uris: vec![REDIRECT.into()],
            ..Registration::default()
        },
    )
    .expect("registers");
    find_client(conn, &registered.client_id).unwrap().unwrap()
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
fn approved_code(conn: &mut PgConnection, client: &AssistantClient) -> (Uuid, String) {
    let now = Utc::now();
    let gm = insert_test_user(conn);
    let world = insert_test_world(conn, gm);
    insert_test_world_member(conn, world, gm, "Owner");
    let id = begin(conn, client, &asking(client), RESOURCE, now).expect("opens");
    let request = open_request(conn, id, gm, now).unwrap().expect("open");
    let url = approve(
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
    .unwrap();
    let url = url::Url::parse(&url).unwrap();
    assert!(url.as_str().starts_with(REDIRECT));
    let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(pairs["state"], "xyz");
    (gm, pairs["code"].clone())
}

fn revoked(conn: &mut PgConnection, connection: Uuid) -> Option<String> {
    assistant_connections::table
        .find(connection)
        .select(assistant_connections::revoked_reason)
        .first(conn)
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

#[test]
fn registration_refuses_confidential_clients_and_bad_redirects() {
    let mut conn = try_test_connection().expect("db");
    let confidential = Registration {
        redirect_uris: vec![REDIRECT.into()],
        token_endpoint_auth_method: Some("client_secret_basic".into()),
        ..Registration::default()
    };
    assert!(register(&mut conn, &confidential).is_err());
    let wildcard = Registration {
        redirect_uris: vec!["https://*.example/cb".into()],
        ..Registration::default()
    };
    assert!(register(&mut conn, &wildcard).is_err());
    assert!(
        register(&mut conn, &Registration::default()).is_err(),
        "no redirect"
    );
    let implicit = Registration {
        redirect_uris: vec![REDIRECT.into()],
        response_types: vec!["token".into()],
        ..Registration::default()
    };
    assert!(register(&mut conn, &implicit).is_err());
}

#[test]
fn authorise_refuses_plain_pkce_a_wrong_resource_and_a_strange_redirect() {
    let mut conn = try_test_connection().expect("db");
    let client = client(&mut conn);
    let now = Utc::now();

    let plain = AuthorizeRequest {
        code_challenge_method: Some("plain".into()),
        ..asking(&client)
    };
    assert!(matches!(
        begin(&mut conn, &client, &plain, RESOURCE, now),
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
        begin(&mut conn, &client, &elsewhere, RESOURCE, now),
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
        begin(&mut conn, &client, &strange, RESOURCE, now),
        Err(AuthorizeError::Page(_))
    ));

    let unknown_scope = AuthorizeRequest {
        scope: Some("world:delete".into()),
        ..asking(&client)
    };
    assert!(matches!(
        begin(&mut conn, &client, &unknown_scope, RESOURCE, now),
        Err(AuthorizeError::Redirect {
            error: "invalid_scope",
            ..
        })
    ));
}

#[test]
fn a_consent_request_is_answered_once_by_one_person_before_it_expires() {
    let mut conn = try_test_connection().expect("db");
    let client = client(&mut conn);
    let now = Utc::now();
    let (alice, bob) = (insert_test_user(&mut conn), insert_test_user(&mut conn));
    let id = begin(&mut conn, &client, &asking(&client), RESOURCE, now).unwrap();
    assert!(
        open_request(&mut conn, id, alice, now).unwrap().is_some(),
        "the first opener"
    );
    assert!(
        open_request(&mut conn, id, bob, now).unwrap().is_none(),
        "not someone else's"
    );
    assert!(
        open_request(&mut conn, id, alice, now + CONSENT_LIFETIME)
            .unwrap()
            .is_none(),
        "expired"
    );
    let request = open_request(&mut conn, id, alice, now).unwrap().unwrap();
    let back = decline(&mut conn, &request, now).unwrap();
    assert!(
        back.contains("error=access_denied") && back.contains("state=xyz"),
        "{back}"
    );
    assert!(
        open_request(&mut conn, id, alice, now).unwrap().is_none(),
        "decided"
    );
}

#[test]
fn a_code_is_used_once_and_a_second_use_ends_the_connection() {
    let mut conn = try_test_connection().expect("db");
    let client = client(&mut conn);
    let (_, code) = approved_code(&mut conn, &client);
    let now = Utc::now();

    let wrong_verifier = exchange_code(
        &mut conn,
        &code,
        REDIRECT,
        &client.client_id,
        "not-the-verifier",
        now,
    );
    assert_eq!(wrong_verifier.unwrap_err().error, "invalid_grant");
    let wrong_redirect = exchange_code(
        &mut conn,
        &code,
        "http://127.0.0.1:33418/other",
        &client.client_id,
        VERIFIER,
        now,
    );
    assert_eq!(wrong_redirect.unwrap_err().error, "invalid_grant");

    let (connection, pair) =
        exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now)
            .expect("exchanges");
    assert_eq!(pair.token_type, "Bearer");
    assert_eq!(pair.scope, "lore:write world:read");
    assert!(
        super::super::tokens::grant_for_access_token(&mut conn, &pair.access_token, now)
            .unwrap()
            .is_some()
    );

    assert!(exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now).is_err());
    assert_eq!(
        revoked(&mut conn, connection).as_deref(),
        Some("reuse_detected")
    );
    assert!(
        super::super::tokens::grant_for_access_token(&mut conn, &pair.access_token, now)
            .unwrap()
            .is_none(),
        "the access token the code gave is dead too"
    );
}

#[test]
fn an_expired_code_is_refused() {
    let mut conn = try_test_connection().expect("db");
    let client = client(&mut conn);
    let (_, code) = approved_code(&mut conn, &client);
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
        .is_err()
    );
}

#[test]
fn a_refresh_rotates_reuse_ends_the_connection_and_scopes_never_widen() {
    let mut conn = try_test_connection().expect("db");
    let client = client(&mut conn);
    let (_, code) = approved_code(&mut conn, &client);
    let now = Utc::now();
    let (connection, first) =
        exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now).unwrap();

    let wider = refresh(
        &mut conn,
        &first.refresh_token,
        &client.client_id,
        Some("world:read lore:write items:write"),
        now,
    );
    assert_eq!(wider.unwrap_err().error, "invalid_scope");

    let (_, second) = refresh(
        &mut conn,
        &first.refresh_token,
        &client.client_id,
        None,
        now,
    )
    .expect("rotates");
    assert_ne!(second.refresh_token, first.refresh_token);
    assert_eq!(second.scope, first.scope);
    assert!(revoked(&mut conn, connection).is_none());

    assert!(
        refresh(
            &mut conn,
            &first.refresh_token,
            &client.client_id,
            None,
            now
        )
        .is_err(),
        "a replaced token"
    );
    assert_eq!(
        revoked(&mut conn, connection).as_deref(),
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
        .is_err(),
        "the connection has ended"
    );
}

#[test]
fn a_refresh_token_belongs_to_its_client() {
    let mut conn = try_test_connection().expect("db");
    let client_a = client(&mut conn);
    let client_b = client(&mut conn);
    let (_, code) = approved_code(&mut conn, &client_a);
    let now = Utc::now();
    let (_, pair) = exchange_code(
        &mut conn,
        &code,
        REDIRECT,
        &client_a.client_id,
        VERIFIER,
        now,
    )
    .unwrap();
    assert!(
        refresh(
            &mut conn,
            &pair.refresh_token,
            &client_b.client_id,
            None,
            now
        )
        .is_err()
    );
}

#[test]
fn revoking_a_refresh_token_ends_the_connection_and_an_access_token_only_itself() {
    let mut conn = try_test_connection().expect("db");
    let client = client(&mut conn);
    let now = Utc::now();
    let (_, code) = approved_code(&mut conn, &client);
    let (connection, pair) =
        exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now).unwrap();

    revoke(&mut conn, &pair.access_token, &client.client_id, now).unwrap();
    assert!(
        super::super::tokens::grant_for_access_token(&mut conn, &pair.access_token, now)
            .unwrap()
            .is_none()
    );
    assert!(revoked(&mut conn, connection).is_none(), "only the token");

    revoke(&mut conn, "never-issued", &client.client_id, now).unwrap();
    revoke(&mut conn, &pair.refresh_token, &client.client_id, now).unwrap();
    assert_eq!(revoked(&mut conn, connection).as_deref(), Some("person"));
}

#[test]
fn an_idle_connection_cannot_refresh() {
    let mut conn = try_test_connection().expect("db");
    let client = client(&mut conn);
    let now = Utc::now();
    let (_, code) = approved_code(&mut conn, &client);
    let (connection, pair) =
        exchange_code(&mut conn, &code, REDIRECT, &client.client_id, VERIFIER, now).unwrap();
    let later = now + crate::mcp::grant::IDLE_LIMIT + Duration::days(1);
    assert!(
        refresh(
            &mut conn,
            &pair.refresh_token,
            &client.client_id,
            None,
            later
        )
        .is_err()
    );
    assert_eq!(revoked(&mut conn, connection).as_deref(), Some("idle"));
}
