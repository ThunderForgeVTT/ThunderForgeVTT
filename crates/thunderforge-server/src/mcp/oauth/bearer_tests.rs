use axum::http::HeaderValue;
use uuid::Uuid;

use super::*;
use crate::mcp::oauth::tokens::{grant_for_access_token, issue_access_token_pg};
use crate::test_support::pg::{insert_test_user, test_db};
use crate::test_support::test_app_state;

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

async fn connection(conn: &mut sqlx::PgConnection) -> Uuid {
    let user = insert_test_user(&mut test_db());
    let client = sqlx::query_scalar!(
        "INSERT INTO assistant_clients (client_id, client_name, redirect_uris, registration)
         VALUES ($1, 'Test assistant', $2, 'dynamic')
         RETURNING id",
        format!("test-{}", Uuid::new_v4()),
        &["http://localhost/cb".to_owned()][..],
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    sqlx::query_scalar!(
        "INSERT INTO assistant_connections
             (user_id, client_id, client_name, scopes, created_by, updated_by)
         VALUES ($1, $2, 'Test assistant', $3, $1, $1)
         RETURNING id",
        user,
        client,
        &["world:read".to_owned()][..],
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_live_token_carries_its_connections_grant() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .expect("the test database");
    let id = connection(&mut conn).await;
    let now = chrono::Utc::now();
    let secret = issue_access_token_pg(&mut conn, id, now).await.unwrap();
    let grant = grant_for_access_token(&mut conn, &secret, now)
        .await
        .unwrap()
        .expect("a grant");
    assert_eq!(grant.connection_id, id);
    assert!(grant.scopes.contains("world:read"));
    // Only the hash is stored.
    let stored: Vec<Vec<u8>> = sqlx::query_scalar!(
        "SELECT token_hash FROM assistant_tokens WHERE connection_id = $1",
        id,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert_eq!(stored, vec![hash_secret(&secret)]);
}

#[tokio::test]
async fn an_expired_token_or_a_revoked_connection_carries_nothing() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .expect("the test database");
    let id = connection(&mut conn).await;
    let now = chrono::Utc::now();
    let secret = issue_access_token_pg(&mut conn, id, now).await.unwrap();
    let later = now + chrono::Duration::hours(2);
    assert!(
        grant_for_access_token(&mut conn, &secret, later)
            .await
            .unwrap()
            .is_none()
    );

    sqlx::query!(
        "UPDATE assistant_connections SET revoked_at = $1, revoked_reason = 'person'
         WHERE id = $2",
        now,
        id,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    assert!(
        grant_for_access_token(&mut conn, &secret, now)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        grant_for_access_token(&mut conn, "not-a-token", now)
            .await
            .unwrap()
            .is_none()
    );
}
