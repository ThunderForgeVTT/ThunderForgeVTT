//! The authorisation server's state: the writes, on the rules `store.rs`
//! holds. The token endpoint's grants live here too.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use super::store::{
    ApprovedWorld, AuthorizeError, AuthorizeRequest, CODE_LIFETIME, CONSENT_LIFETIME,
    CheckedAuthorize, ConsentRequest, RegisteredClient, Registration, TokenError, TokenPair,
    check_authorize, check_registration, client_name, invalid_grant, redirect_with,
};
use super::tokens::{hash_secret, issue_access_token_pg, new_secret};
use crate::mcp::grant::Perspective;
use crate::mcp::grant::load_live_grant;
use crate::mcp::models::AssistantClient;
use crate::mcp::scopes::parse_scopes;

/// Registers a public client; returns its `client_id`.
pub async fn register_pg(
    conn: &mut PgConnection,
    request: &Registration,
) -> Result<RegisteredClient, String> {
    check_registration(request)?;
    let name = client_name(request.client_name.as_deref());
    let client_id = Uuid::new_v4().to_string();
    insert_client_pg(conn, &client_id, &name, &request.redirect_uris, "dynamic")
        .await
        .map_err(|e| e.to_string())?;
    Ok(RegisteredClient {
        client_id,
        client_name: name,
        redirect_uris: request.redirect_uris.clone(),
    })
}

/// Registers a client, or updates the name and redirect URIs of one already
/// registered under `client_id`.
pub async fn insert_client_pg(
    conn: &mut PgConnection,
    client_id: &str,
    name: &str,
    redirect_uris: &[String],
    registration: &str,
) -> Result<AssistantClient, sqlx::Error> {
    sqlx::query_as!(
        AssistantClient,
        r#"INSERT INTO assistant_clients (client_id, client_name, redirect_uris, registration)
           VALUES ($1, $2, $3, $4)
           ON CONFLICT (client_id) DO UPDATE SET client_name = $2, redirect_uris = $3
           RETURNING id, client_id, client_name,
                     redirect_uris AS "redirect_uris: Vec<Option<String>>",
                     registration, created_at"#,
        client_id,
        name,
        redirect_uris,
        registration,
    )
    .fetch_one(conn)
    .await
}

/// The client registered under `client_id`, if any.
pub async fn find_client_pg(
    conn: &mut PgConnection,
    client_id: &str,
) -> Result<Option<AssistantClient>, sqlx::Error> {
    sqlx::query_as!(
        AssistantClient,
        r#"SELECT id, client_id, client_name,
                  redirect_uris AS "redirect_uris: Vec<Option<String>>",
                  registration, created_at
           FROM assistant_clients WHERE client_id = $1 LIMIT 1"#,
        client_id,
    )
    .fetch_optional(conn)
    .await
}

/// Checks a request against its client and opens a consent request.
pub async fn begin_pg(
    conn: &mut PgConnection,
    client: &AssistantClient,
    request: &AuthorizeRequest,
    resource: &str,
    now: DateTime<Utc>,
) -> Result<Uuid, AuthorizeError> {
    let CheckedAuthorize {
        redirect_uri,
        challenge,
        scopes,
    } = check_authorize(client, request, resource)?;
    sqlx::query_scalar!(
        "INSERT INTO assistant_consent_requests
             (client_id, redirect_uri, state, code_challenge, requested_scopes, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id",
        client.id,
        redirect_uri,
        request.state,
        challenge,
        &scopes,
        now + CONSENT_LIFETIME,
    )
    .fetch_one(conn)
    .await
    .map_err(|e| AuthorizeError::Page(e.to_string()))
}

/// An undecided, unexpired request, which `user_id` may answer: the first
/// person to open it claims it.
pub async fn open_request_pg(
    conn: &mut PgConnection,
    id: Uuid,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<ConsentRequest>, sqlx::Error> {
    let Some(request) = sqlx::query_as!(
        ConsentRequest,
        r#"SELECT id, client_id, redirect_uri, state, code_challenge,
                  requested_scopes AS "requested_scopes: Vec<Option<String>>",
                  user_id, decided_at, outcome, expires_at
           FROM assistant_consent_requests WHERE id = $1"#,
        id,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    if request.decided_at.is_some() || request.expires_at <= now {
        return Ok(None);
    }
    match request.user_id {
        Some(owner) if owner != user_id => Ok(None),
        Some(_) => Ok(Some(request)),
        None => {
            sqlx::query!(
                "UPDATE assistant_consent_requests SET user_id = $1
                 WHERE id = $2 AND user_id IS NULL",
                user_id,
                id,
            )
            .execute(&mut *conn)
            .await?;
            Ok(Some(ConsentRequest {
                user_id: Some(user_id),
                ..request
            }))
        }
    }
}

/// Approves `request`: makes the connection and its worlds, and a code. The
/// URL to send the person to. `scopes` are what the person kept of those
/// asked for; the caller checks they are a subset.
pub async fn approve_pg(
    conn: &mut PgConnection,
    request: &ConsentRequest,
    user_id: Uuid,
    worlds: &[ApprovedWorld],
    scopes: &[String],
    now: DateTime<Utc>,
) -> Result<String, sqlx::Error> {
    let mut tx = conn.begin().await?;
    let client = sqlx::query!(
        "SELECT id, client_name FROM assistant_clients WHERE id = $1",
        request.client_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    let connection_id = sqlx::query_scalar!(
        "INSERT INTO assistant_connections
             (user_id, client_id, client_name, scopes, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $1, $1)
         RETURNING id",
        user_id,
        client.id,
        client.client_name,
        scopes,
    )
    .fetch_one(&mut *tx)
    .await?;
    for world in worlds {
        sqlx::query!(
            "INSERT INTO assistant_connection_worlds
                 (connection_id, world_id, perspective, actor_id)
             VALUES ($1, $2, $3, $4)",
            connection_id,
            world.world_id,
            world.perspective.as_str(),
            match world.perspective {
                Perspective::GameMaster => None,
                Perspective::Character => world.actor_id,
            },
        )
        .execute(&mut *tx)
        .await?;
    }
    let code = new_secret();
    sqlx::query!(
        "INSERT INTO assistant_auth_codes
             (code_hash, connection_id, consent_request_id, expires_at)
         VALUES ($1, $2, $3, $4)",
        hash_secret(&code),
        connection_id,
        request.id,
        now + CODE_LIFETIME,
    )
    .execute(&mut *tx)
    .await?;
    decide_pg(&mut tx, request.id, "granted", now).await?;
    tx.commit().await?;
    Ok(redirect_with(
        &request.redirect_uri,
        &[("code", &code)],
        request.state.as_deref(),
    ))
}

/// Declines `request`; the URL to send the person back to.
pub async fn decline_pg(
    conn: &mut PgConnection,
    request: &ConsentRequest,
    now: DateTime<Utc>,
) -> Result<String, sqlx::Error> {
    decide_pg(conn, request.id, "declined", now).await?;
    Ok(redirect_with(
        &request.redirect_uri,
        &[("error", "access_denied")],
        request.state.as_deref(),
    ))
}

async fn decide_pg(
    conn: &mut PgConnection,
    id: Uuid,
    outcome: &str,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "UPDATE assistant_consent_requests SET decided_at = $1, outcome = $2 WHERE id = $3",
        now,
        outcome,
        id,
    )
    .execute(conn)
    .await?
    .rows_affected())
}

/// Ends a connection, saying why.
pub async fn revoke_connection_pg(
    conn: &mut PgConnection,
    connection_id: Uuid,
    reason: &str,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "UPDATE assistant_connections SET revoked_at = $1, revoked_reason = $2
         WHERE id = $3 AND revoked_at IS NULL",
        now,
        reason,
        connection_id,
    )
    .execute(conn)
    .await?
    .rows_affected())
}

fn db(e: sqlx::Error) -> TokenError {
    TokenError {
        error: "server_error",
        description: e.to_string(),
    }
}

fn s256(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

async fn pair(
    conn: &mut PgConnection,
    connection_id: Uuid,
    now: DateTime<Utc>,
) -> Result<TokenPair, TokenError> {
    let Some(grant) = load_live_grant(conn, connection_id, now)
        .await
        .map_err(db)?
    else {
        return Err(invalid_grant("this connection has ended"));
    };
    let access_token = issue_access_token_pg(conn, connection_id, now)
        .await
        .map_err(db)?;
    let refresh_token = new_secret();
    sqlx::query!(
        "INSERT INTO assistant_tokens (token_hash, connection_id, kind, expires_at)
         VALUES ($1, $2, 'refresh', NULL)",
        hash_secret(&refresh_token),
        connection_id,
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?;
    Ok(TokenPair {
        access_token,
        token_type: "Bearer",
        expires_in: super::tokens::ACCESS_LIFETIME.num_seconds(),
        refresh_token,
        scope: grant.scopes.into_iter().collect::<Vec<_>>().join(" "),
    })
}

/// `grant_type=authorization_code`. A code is used once; a second use ends
/// the connection it made (RFC 6749 §4.1.2).
///
/// A refusal that ends the connection commits that ending; any other
/// refusal rolls the transaction back.
pub async fn exchange_code(
    conn: &mut PgConnection,
    code: &str,
    redirect_uri: &str,
    client_id: &str,
    verifier: &str,
    now: DateTime<Utc>,
) -> Result<(Uuid, TokenPair), TokenError> {
    let mut tx = conn.begin().await.map_err(db)?;
    let row = sqlx::query!(
        "SELECT connection_id, consent_request_id, expires_at, used_at
         FROM assistant_auth_codes WHERE code_hash = $1
         LIMIT 1
         FOR UPDATE",
        hash_secret(code),
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?;
    let Some(row) = row else {
        return Err(invalid_grant("unknown code"));
    };
    let connection_id = row.connection_id;
    let request = sqlx::query!(
        "SELECT client_id, redirect_uri, code_challenge
         FROM assistant_consent_requests WHERE id = $1",
        row.consent_request_id,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    // Spec 124 (R8): the client first. Another client presenting a leaked
    // code learns nothing and ends nothing; only a replay by the client the
    // code was issued to trips the reuse alarm.
    let client = find_client_pg(&mut tx, client_id).await.map_err(db)?;
    if client.is_none_or(|c| c.id != request.client_id) {
        return Err(invalid_grant("the code was issued to another client"));
    }
    if row.used_at.is_some() {
        revoke_connection_pg(&mut tx, connection_id, "reuse_detected", now)
            .await
            .map_err(db)?;
        tx.commit().await.map_err(db)?;
        return Err(invalid_grant(
            "this code was already used; its connection has ended",
        ));
    }
    if row.expires_at <= now {
        return Err(invalid_grant("this code has expired"));
    }
    if request.redirect_uri != redirect_uri {
        return Err(invalid_grant(
            "the redirect URI differs from the authorisation's",
        ));
    }
    if s256(verifier) != request.code_challenge {
        return Err(invalid_grant("the code verifier does not match"));
    }
    sqlx::query!(
        "UPDATE assistant_auth_codes SET used_at = $1 WHERE code_hash = $2",
        now,
        hash_secret(code),
    )
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    let answer = pair(&mut tx, connection_id, now).await;
    tx.commit().await.map_err(db)?;
    answer.map(|p| (connection_id, p))
}

/// `grant_type=refresh_token`. The old token is replaced; presenting a
/// replaced one ends the connection. Scopes never widen: a narrower `scope`
/// is refused rather than honoured, since the connection's scopes are what
/// its person consented to.
pub async fn refresh(
    conn: &mut PgConnection,
    token: &str,
    client_id: &str,
    scope: Option<&str>,
    now: DateTime<Utc>,
) -> Result<(Uuid, TokenPair), TokenError> {
    let mut tx = conn.begin().await.map_err(db)?;
    let row = sqlx::query!(
        "SELECT connection_id, kind, replaced_by FROM assistant_tokens
         WHERE token_hash = $1
         LIMIT 1
         FOR UPDATE",
        hash_secret(token),
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?;
    let Some(row) = row else {
        return Err(invalid_grant("unknown refresh token"));
    };
    let connection_id = row.connection_id;
    if row.kind != "refresh" {
        return Err(invalid_grant("not a refresh token"));
    }
    let connection = sqlx::query!(
        r#"SELECT client_id, scopes AS "scopes: Vec<Option<String>>"
           FROM assistant_connections WHERE id = $1"#,
        connection_id,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    // Spec 124 (R8): the client first, as for a code.
    if find_client_pg(&mut tx, client_id)
        .await
        .map_err(db)?
        .is_none_or(|c| c.id != connection.client_id)
    {
        return Err(invalid_grant("the refresh token belongs to another client"));
    }
    if row.replaced_by.is_some() {
        revoke_connection_pg(&mut tx, connection_id, "reuse_detected", now)
            .await
            .map_err(db)?;
        tx.commit().await.map_err(db)?;
        return Err(invalid_grant(
            "this refresh token was already used; its connection has ended",
        ));
    }
    if let Some(asked) = scope {
        let have: std::collections::BTreeSet<String> =
            connection.scopes.into_iter().flatten().collect();
        let asked = parse_scopes(asked).map_err(|e| TokenError {
            error: "invalid_scope",
            description: e,
        })?;
        if asked != have {
            return Err(TokenError {
                error: "invalid_scope",
                description: "a refresh keeps the scopes the person consented to".to_owned(),
            });
        }
    }
    // An ended connection is an answer, not a failure: committed, so an
    // idle one found here stays marked idle.
    let next = match pair(&mut tx, connection_id, now).await {
        Ok(next) => next,
        Err(refused) => {
            tx.commit().await.map_err(db)?;
            return Err(refused);
        }
    };
    sqlx::query!(
        "UPDATE assistant_tokens SET replaced_by = $1 WHERE token_hash = $2",
        hash_secret(&next.refresh_token),
        hash_secret(token),
    )
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok((connection_id, next))
}

/// RFC 7009: answers nothing either way. A refresh token ends its connection;
/// an access token only itself. The connection whose cached grants should be
/// forgotten, when it was one of the client's (spec 124 R1).
pub async fn revoke(
    conn: &mut PgConnection,
    token: &str,
    client_id: &str,
    now: DateTime<Utc>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT connection_id, kind FROM assistant_tokens WHERE token_hash = $1 LIMIT 1",
        hash_secret(token),
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let client_uuid = sqlx::query_scalar!(
        "SELECT client_id FROM assistant_connections WHERE id = $1",
        row.connection_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    if find_client_pg(conn, client_id)
        .await?
        .is_none_or(|c| c.id != client_uuid)
    {
        return Ok(None);
    }
    if row.kind == "refresh" {
        // The client acting for its person: the person's own ending. The
        // trigger announces it to every process.
        revoke_connection_pg(conn, row.connection_id, "person", now).await?;
    } else {
        sqlx::query!(
            "DELETE FROM assistant_tokens WHERE token_hash = $1",
            hash_secret(token),
        )
        .execute(&mut *conn)
        .await?;
        // Only the token ended, but other processes may have its grant
        // cached: they forget the connection's and read it again.
        sqlx::query!(
            "SELECT pg_notify('assistant_connection_ended', $1)",
            row.connection_id.to_string(),
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(Some(row.connection_id))
}
