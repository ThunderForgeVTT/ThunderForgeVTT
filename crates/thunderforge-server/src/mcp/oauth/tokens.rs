//! Tokens and codes: random, shown once, stored only as SHA-256 hashes.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use rand::RngExt as _;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::mcp::grant::{McpGrant, load_live_grant};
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

/// The live grant behind an access token, or `None`: unknown, expired, not
/// an access token, or its connection is no longer live.
pub fn grant_for_access_token(
    conn: &mut PgConnection,
    secret: &str,
    now: DateTime<Utc>,
) -> QueryResult<Option<McpGrant>> {
    let connection_id: Option<Uuid> = assistant_tokens::table
        .filter(assistant_tokens::token_hash.eq(hash_secret(secret)))
        .filter(assistant_tokens::kind.eq("access"))
        .filter(assistant_tokens::expires_at.gt(now))
        .select(assistant_tokens::connection_id)
        .first(conn)
        .optional()?;
    match connection_id {
        Some(id) => load_live_grant(conn, id, now),
        None => Ok(None),
    }
}
