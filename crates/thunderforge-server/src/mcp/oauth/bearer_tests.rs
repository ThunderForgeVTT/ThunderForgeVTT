use axum::http::HeaderValue;
use diesel::prelude::*;
use uuid::Uuid;

use super::*;
use crate::mcp::oauth::tokens::{grant_for_access_token, issue_access_token};
use crate::schema::{assistant_clients, assistant_connections, assistant_tokens};
use crate::test_support::{insert_test_user, try_test_connection};

#[test]
fn the_token_comes_from_a_bearer_header_only() {
    let header = |v: &str| HeaderValue::from_str(v).unwrap();
    assert_eq!(bearer_token(Some(&header("Bearer abc"))), Some("abc"));
    assert_eq!(bearer_token(Some(&header("bearer  abc "))), Some("abc"));
    assert_eq!(bearer_token(Some(&header("Basic abc"))), None);
    assert_eq!(bearer_token(Some(&header("Bearer "))), None);
    assert_eq!(bearer_token(None), None);
}

#[test]
fn a_401_says_where_the_metadata_is() {
    let response = unauthorized("https://vtt.example");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers()[header::WWW_AUTHENTICATE],
        r#"Bearer resource_metadata="https://vtt.example/.well-known/oauth-protected-resource""#
    );
}

#[test]
fn switched_off_is_a_403_with_words() {
    let response = switched_off();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

fn connection(conn: &mut PgConnection) -> Uuid {
    let user = insert_test_user(conn);
    let client: Uuid = diesel::insert_into(assistant_clients::table)
        .values((
            assistant_clients::client_id.eq(format!("test-{}", Uuid::new_v4())),
            assistant_clients::client_name.eq("Test assistant"),
            assistant_clients::redirect_uris.eq(vec![Some("http://localhost/cb".to_owned())]),
            assistant_clients::registration.eq("dynamic"),
        ))
        .returning(assistant_clients::id)
        .get_result(conn)
        .unwrap();
    diesel::insert_into(assistant_connections::table)
        .values((
            assistant_connections::user_id.eq(user),
            assistant_connections::client_id.eq(client),
            assistant_connections::client_name.eq("Test assistant"),
            assistant_connections::scopes.eq(vec![Some("world:read".to_owned())]),
            assistant_connections::created_by.eq(user),
            assistant_connections::updated_by.eq(user),
        ))
        .returning(assistant_connections::id)
        .get_result(conn)
        .unwrap()
}

#[test]
fn a_live_token_carries_its_connections_grant() {
    let mut conn = try_test_connection().expect("the test database");
    let id = connection(&mut conn);
    let now = chrono::Utc::now();
    let secret = issue_access_token(&mut conn, id, now).unwrap();
    let grant = grant_for_access_token(&mut conn, &secret, now)
        .unwrap()
        .expect("a grant");
    assert_eq!(grant.connection_id, id);
    assert!(grant.scopes.contains("world:read"));
    // Only the hash is stored.
    let stored: Vec<Vec<u8>> = assistant_tokens::table
        .filter(assistant_tokens::connection_id.eq(id))
        .select(assistant_tokens::token_hash)
        .load(&mut conn)
        .unwrap();
    assert_eq!(stored, vec![hash_secret(&secret)]);
}

#[test]
fn an_expired_token_or_a_revoked_connection_carries_nothing() {
    let mut conn = try_test_connection().expect("the test database");
    let id = connection(&mut conn);
    let now = chrono::Utc::now();
    let secret = issue_access_token(&mut conn, id, now).unwrap();
    let later = now + chrono::Duration::hours(2);
    assert!(
        grant_for_access_token(&mut conn, &secret, later)
            .unwrap()
            .is_none()
    );

    diesel::update(assistant_connections::table.find(id))
        .set((
            assistant_connections::revoked_at.eq(now),
            assistant_connections::revoked_reason.eq("person"),
        ))
        .execute(&mut conn)
        .unwrap();
    assert!(
        grant_for_access_token(&mut conn, &secret, now)
            .unwrap()
            .is_none()
    );
    assert!(
        grant_for_access_token(&mut conn, "not-a-token", now)
            .unwrap()
            .is_none()
    );
}
