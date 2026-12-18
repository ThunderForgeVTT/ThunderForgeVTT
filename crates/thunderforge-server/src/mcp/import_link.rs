//! Spec 107 US5 (R14): a link an assistant hands its person, into the book
//! import in their own browser.
//!
//! An assistant cannot send a PDF; spec 049 reads books in the browser. So
//! the assistant asks for a link (`assistantImportLink`, scope
//! `source:write`), the person opens it, and the library page:
//!
//! 1. **redeems** it: the token works for the person it was issued to, once,
//!    within [`LIFETIME`], and names the world to switch the book on in;
//! 2. runs the ordinary import;
//! 3. **attributes** the book to the link, which records its size so it
//!    counts in that connection's usage (R12).
//!
//! The token is shown once and stored only as its SHA-256 hash.

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::mcp::oauth::tokens::{hash_secret, new_secret};

/// How long a link works.
pub const LIFETIME: chrono::Duration = chrono::Duration::minutes(30);

/// Why a link did not open. Someone else's link reads as an unknown one, so
/// a link proves nothing about whose it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Unknown,
    Used,
    Expired,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Refusal::Unknown => "This import link is not one of yours.",
            Refusal::Used => "This import link has already been used.",
            Refusal::Expired => "This import link has expired. Ask your assistant for a new one.",
        }
    }
}

/// What an opened link leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redeemed {
    pub world_id: Uuid,
    pub world_name: String,
}

/// Issues a link for `user_id`'s connection, returning the token and when it
/// stops working.
pub async fn issue(
    conn: &mut PgConnection,
    connection_id: Uuid,
    user_id: Uuid,
    world_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(String, DateTime<Utc>), sqlx::Error> {
    let token = new_secret();
    let expires_at = now + LIFETIME;
    sqlx::query!(
        "INSERT INTO assistant_import_links
           (token_hash, connection_id, user_id, world_id, expires_at, created_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
        hash_secret(&token),
        connection_id,
        user_id,
        world_id,
        expires_at,
        now,
    )
    .execute(&mut *conn)
    .await?;
    Ok((token, expires_at))
}

/// Spec 118 (T037): a link onto one character's sheet import, for a sheet
/// the assistant cannot download (a PDF the person has). Redeemed like a
/// book's link; it leads to that character's import page.
pub async fn issue_sheet(
    conn: &mut PgConnection,
    connection_id: Uuid,
    user_id: Uuid,
    world_id: Uuid,
    actor_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(String, DateTime<Utc>), sqlx::Error> {
    let token = new_secret();
    let expires_at = now + LIFETIME;
    sqlx::query!(
        "INSERT INTO assistant_import_links
           (token_hash, connection_id, user_id, world_id, expires_at, created_at, kind, actor_id)
         VALUES ($1, $2, $3, $4, $5, $6, 'sheet', $7)",
        hash_secret(&token),
        connection_id,
        user_id,
        world_id,
        expires_at,
        now,
        actor_id,
    )
    .execute(&mut *conn)
    .await?;
    Ok((token, expires_at))
}

/// Opens a link for `user_id`, once. The claim is one conditional update, so
/// two tabs opening it at once cannot both succeed.
pub async fn redeem(
    conn: &mut PgConnection,
    token: &str,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Result<Redeemed, Refusal>, sqlx::Error> {
    let hash = hash_secret(token);
    let claimed = sqlx::query_scalar!(
        "UPDATE assistant_import_links SET used_at = $3
         WHERE token_hash = $1 AND user_id = $2 AND used_at IS NULL AND expires_at > $3
         RETURNING world_id",
        hash,
        user_id,
        now,
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(world_id) = claimed else {
        let row = sqlx::query_scalar!(
            "SELECT used_at FROM assistant_import_links
             WHERE token_hash = $1 AND user_id = $2 LIMIT 1",
            hash,
            user_id,
        )
        .fetch_optional(&mut *conn)
        .await?;
        return Ok(Err(match row {
            None => Refusal::Unknown,
            Some(Some(_)) => Refusal::Used,
            Some(None) => Refusal::Expired,
        }));
    };
    let world_name = sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world_id)
        .fetch_one(&mut *conn)
        .await?;
    Ok(Ok(Redeemed {
        world_id,
        world_name,
    }))
}

/// Records the book an opened link led to, and its size: the bytes of its
/// entries as stored. Only the link's own person, only a book they own, only
/// once. `false` when nothing was recorded.
pub async fn attribute(
    conn: &mut PgConnection,
    token: &str,
    user_id: Uuid,
    compendium_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let owned = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM compendiums WHERE id = $1 AND owner_user_id = $2"#,
        compendium_id,
        user_id,
    )
    .fetch_one(&mut *conn)
    .await?
        == 1;
    if !owned {
        return Ok(false);
    }
    let bytes = book_bytes(conn, compendium_id).await?;
    let recorded = sqlx::query!(
        "UPDATE assistant_import_links SET compendium_id = $3, bytes = $4
         WHERE token_hash = $1 AND user_id = $2
           AND used_at IS NOT NULL AND compendium_id IS NULL",
        hash_secret(token),
        user_id,
        compendium_id,
        bytes,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(recorded == 1)
}

/// A book's size as stored: its entries' names, fields and prose.
async fn book_bytes(conn: &mut PgConnection, compendium_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT sum(octet_length(name) + octet_length(field_values::text)
             + coalesce(octet_length(prose_text), 0) + coalesce(octet_length(extras::text), 0))
         FROM compendium_entries WHERE compendium_id = $1",
        compendium_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map(|b| b.unwrap_or(0))
}

/// Bytes a connection brought in through import links, since `since` when
/// given.
pub async fn imported_bytes(
    conn: &mut PgConnection,
    connection_id: Uuid,
    since: Option<DateTime<Utc>>,
) -> Result<i64, sqlx::Error> {
    // `sum` of a bigint is numeric; cast back rather than carry a decimal type.
    sqlx::query_scalar!(
        r#"SELECT coalesce(sum(bytes), 0)::bigint AS "bytes!" FROM assistant_import_links
           WHERE connection_id = $1 AND ($2::timestamptz IS NULL OR used_at >= $2)"#,
        connection_id,
        since,
    )
    .fetch_one(&mut *conn)
    .await
}

#[cfg(test)]
#[path = "import_link_tests.rs"]
mod tests;
