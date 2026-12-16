//! Tokens and codes: random, shown once, stored only as SHA-256 hashes.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use rand::RngExt as _;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::mcp::grant::McpGrant;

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
        Some(id) => crate::mcp::grant::load_live_grant(conn, id, now).await,
        None => Ok(None),
    }
}
