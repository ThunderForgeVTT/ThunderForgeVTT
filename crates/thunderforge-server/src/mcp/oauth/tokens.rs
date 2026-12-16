//! Tokens and codes: random, shown once, stored only as SHA-256 hashes.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use rand::RngExt as _;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::mcp::grant::{McpGrant, NotLive, Perspective, WorldGrant, liveness};
use crate::mcp::models::NewAssistantToken;
use crate::schema::assistant_tokens;

/// How long an access token lasts; a refresh token renews it.
pub const ACCESS_LIFETIME: chrono::Duration = chrono::Duration::hours(1);

/// 32 random bytes, base64url without padding.
pub fn new_secret() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn hash_secret(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

/// Issues an access token for a connection, returning the secret.
pub fn issue_access_token(
    conn: &mut PgConnection,
    connection_id: Uuid,
    now: DateTime<Utc>,
) -> QueryResult<String> {
    let secret = new_secret();
    diesel::insert_into(assistant_tokens::table)
        .values(NewAssistantToken {
            token_hash: hash_secret(&secret),
            connection_id,
            kind: "access",
            expires_at: Some(now + ACCESS_LIFETIME),
        })
        .execute(conn)?;
    Ok(secret)
}

/// [`issue_access_token`] through sqlx (spec 109).
pub async fn issue_access_token_pg(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
    now: DateTime<Utc>,
) -> Result<String, sqlx::Error> {
    let secret = new_secret();
    sqlx::query!(
        "INSERT INTO assistant_tokens (token_hash, connection_id, kind, expires_at)
         VALUES ($1, $2, 'access', $3)",
        hash_secret(&secret),
        connection_id,
        Some(now + ACCESS_LIFETIME),
    )
    .execute(conn)
    .await?;
    Ok(secret)
}

/// The live grant behind an access token, or `None`: unknown, expired, not
/// an access token, or its connection is no longer live.
pub async fn grant_for_access_token(
    conn: &mut sqlx::PgConnection,
    secret: &str,
    now: DateTime<Utc>,
) -> Result<Option<McpGrant>, sqlx::Error> {
    let connection_id = sqlx::query_scalar!(
        "SELECT connection_id FROM assistant_tokens
         WHERE token_hash = $1 AND kind = 'access' AND expires_at > $2
         LIMIT 1",
        hash_secret(secret),
        now,
    )
    .fetch_optional(&mut *conn)
    .await?;
    match connection_id {
        Some(id) => load_live_grant_pg(conn, id, now).await,
        None => Ok(None),
    }
}

/// `crate::mcp::grant::load_live_grant` through sqlx, local until the
/// assistants area has a twin (spec 109): the grant behind a connection, or
/// `None` when it is not live. A connection found idle is revoked here, so
/// the list shows why it ended.
pub(super) async fn load_live_grant_pg(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<McpGrant>, sqlx::Error> {
    let Some(row) = sqlx::query!(
        r#"SELECT id, user_id, client_name, scopes AS "scopes: Vec<Option<String>>",
                  last_used_at, revoked_at
           FROM assistant_connections WHERE id = $1"#,
        connection_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    match liveness(row.revoked_at, row.last_used_at, now) {
        Ok(()) => {}
        Err(NotLive::Revoked) => return Ok(None),
        Err(NotLive::Idle) => {
            sqlx::query!(
                "UPDATE assistant_connections SET revoked_at = $1, revoked_reason = 'idle'
                 WHERE id = $2 AND revoked_at IS NULL",
                now,
                connection_id,
            )
            .execute(&mut *conn)
            .await?;
            return Ok(None);
        }
    }
    let worlds = sqlx::query!(
        "SELECT world_id, perspective, actor_id FROM assistant_connection_worlds
         WHERE connection_id = $1",
        connection_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter_map(|w| {
        Some(WorldGrant {
            world_id: w.world_id,
            perspective: Perspective::parse(&w.perspective)?,
            actor_id: w.actor_id,
        })
    })
    .collect();
    Ok(Some(McpGrant {
        connection_id: row.id,
        user_id: row.user_id,
        client_name: row.client_name,
        scopes: crate::mcp::models::strings(row.scopes)
            .into_iter()
            .collect(),
        worlds,
    }))
}
