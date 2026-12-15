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
use diesel::dsl::sql;
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Nullable};
use uuid::Uuid;

use crate::mcp::oauth::tokens::{hash_secret, new_secret};
use crate::schema::{assistant_import_links, compendiums, worlds};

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
pub fn issue(
    conn: &mut PgConnection,
    connection_id: Uuid,
    user_id: Uuid,
    world_id: Uuid,
    now: DateTime<Utc>,
) -> QueryResult<(String, DateTime<Utc>)> {
    let token = new_secret();
    let expires_at = now + LIFETIME;
    diesel::insert_into(assistant_import_links::table)
        .values((
            assistant_import_links::token_hash.eq(hash_secret(&token)),
            assistant_import_links::connection_id.eq(connection_id),
            assistant_import_links::user_id.eq(user_id),
            assistant_import_links::world_id.eq(world_id),
            assistant_import_links::expires_at.eq(expires_at),
            assistant_import_links::created_at.eq(now),
        ))
        .execute(conn)?;
    Ok((token, expires_at))
}

/// Opens a link for `user_id`, once. The claim is one conditional update, so
/// two tabs opening it at once cannot both succeed.
pub fn redeem(
    conn: &mut PgConnection,
    token: &str,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> QueryResult<Result<Redeemed, Refusal>> {
    let hash = hash_secret(token);
    let claimed = diesel::update(
        assistant_import_links::table
            .filter(assistant_import_links::token_hash.eq(&hash))
            .filter(assistant_import_links::user_id.eq(user_id))
            .filter(assistant_import_links::used_at.is_null())
            .filter(assistant_import_links::expires_at.gt(now)),
    )
    .set(assistant_import_links::used_at.eq(now))
    .returning(assistant_import_links::world_id)
    .get_result::<Uuid>(conn)
    .optional()?;
    let Some(world_id) = claimed else {
        let row = assistant_import_links::table
            .filter(assistant_import_links::token_hash.eq(&hash))
            .filter(assistant_import_links::user_id.eq(user_id))
            .select(assistant_import_links::used_at)
            .first::<Option<DateTime<Utc>>>(conn)
            .optional()?;
        return Ok(Err(match row {
            None => Refusal::Unknown,
            Some(Some(_)) => Refusal::Used,
            Some(None) => Refusal::Expired,
        }));
    };
    let world_name = worlds::table
        .find(world_id)
        .select(worlds::name)
        .first::<String>(conn)?;
    Ok(Ok(Redeemed {
        world_id,
        world_name,
    }))
}

/// Records the book an opened link led to, and its size: the bytes of its
/// entries as stored. Only the link's own person, only a book they own, only
/// once. `false` when nothing was recorded.
pub fn attribute(
    conn: &mut PgConnection,
    token: &str,
    user_id: Uuid,
    compendium_id: Uuid,
) -> QueryResult<bool> {
    let owned = compendiums::table
        .find(compendium_id)
        .filter(compendiums::owner_user_id.eq(user_id))
        .count()
        .get_result::<i64>(conn)?
        == 1;
    if !owned {
        return Ok(false);
    }
    let bytes = book_bytes(conn, compendium_id)?;
    let recorded = diesel::update(
        assistant_import_links::table
            .filter(assistant_import_links::token_hash.eq(hash_secret(token)))
            .filter(assistant_import_links::user_id.eq(user_id))
            .filter(assistant_import_links::used_at.is_not_null())
            .filter(assistant_import_links::compendium_id.is_null()),
    )
    .set((
        assistant_import_links::compendium_id.eq(compendium_id),
        assistant_import_links::bytes.eq(bytes),
    ))
    .execute(conn)?;
    Ok(recorded == 1)
}

/// A book's size as stored: its entries' names, fields and prose.
fn book_bytes(conn: &mut PgConnection, compendium_id: Uuid) -> QueryResult<i64> {
    diesel::select(
        sql::<Nullable<BigInt>>(
            "(SELECT sum(octet_length(name) + octet_length(field_values::text) \
             + coalesce(octet_length(prose_text), 0) + coalesce(octet_length(extras::text), 0)) \
             FROM compendium_entries WHERE compendium_id = ",
        )
        .bind::<diesel::sql_types::Uuid, _>(compendium_id)
        .sql(")"),
    )
    .get_result::<Option<i64>>(conn)
    .map(|b| b.unwrap_or(0))
}

/// Bytes a connection brought in through import links, since `since` when
/// given.
pub fn imported_bytes(
    conn: &mut PgConnection,
    connection_id: Uuid,
    since: Option<DateTime<Utc>>,
) -> QueryResult<i64> {
    let mut query = assistant_import_links::table
        .filter(assistant_import_links::connection_id.eq(connection_id))
        .into_boxed();
    if let Some(since) = since {
        query = query.filter(assistant_import_links::used_at.ge(since));
    }
    // `sum` of a bigint is numeric; cast back rather than carry a decimal type.
    query
        .select(sql::<BigInt>("coalesce(sum(bytes), 0)::bigint"))
        .first::<i64>(conn)
}

#[cfg(test)]
#[path = "import_link_tests.rs"]
mod tests;
