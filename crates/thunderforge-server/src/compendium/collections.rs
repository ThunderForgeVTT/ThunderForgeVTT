//! Collections on the shelf: authored content beside imported books (spec 050
//! FR-007 to FR-009c, spec 049 Phase 13).
//!
//! # A collection is a compendium whose origin is authored
//!
//! Same table, same id space, same entries table. FR-008 says a collection
//! behaves identically to a compendium everywhere origin does not decide the
//! answer, and the shelf, the book list, a world's read and a world's deltas
//! all take a compendium id — so one table makes "identically" true by
//! construction, where two would be two paths to keep in step.
//!
//! What origin **does** decide is decided here, and the database agrees:
//!
//! * a collection has no file hash and its entries no page (the migration
//!   ties both to origin, so neither can be invented or left out);
//! * only a collection is written to entry by entry — an imported book's base
//!   is what the book says, and changes only by being read again;
//! * only a collection downloads (FR-009a, FR-009b), and a download carries
//!   only authored content, naming anything it left out (FR-009c).
//!
//! # Every change is a new version
//!
//! Writing or removing an entry moves `base_version` on, the same counter a
//! re-import moves (FR-006). A world reading the collection meets a new
//! version exactly as it meets a re-read book: its deltas attach by kind and
//! name and anything that no longer does is reported, not dropped.
//!
//! Unlike a book's, a collection's previous version is kept (FR-104), by
//! [`crate::compendium::versions`], so any change to it can be undone.

use std::collections::BTreeMap;

use diesel::prelude::*;
use serde::Serialize;
use uuid::Uuid;

use crate::auth::account_ownership::{AccountOwned, AccountOwnershipError, require_account_owner};
use crate::compendium::origin::ContentOrigin;
use crate::compendium::store::{
    Compendium, StoredEntry, compendium_by_id_pg, require_account_owner_pg,
};
use crate::compendium::versions;
use crate::library::deltas::Content;
use crate::schema::{compendium_entries, compendiums};

/// Why a collection was not written or downloaded.
#[derive(Debug, thiserror::Error)]
pub enum CollectionError {
    #[error("{0}")]
    NotYours(#[from] AccountOwnershipError),
    /// An imported book's base is what the book says. It changes by being
    /// read again (FR-006), never an entry at a time.
    #[error(
        "\"{title}\" was read in from a book, so its entries are what the book says; read the book again to change them"
    )]
    ImportedBook { title: String },
    /// FR-009b, which is spec 049 FR-052 and not a new rule.
    #[error(
        "\"{title}\" was read in from a book, and a book read in stays with this account; it cannot be downloaded"
    )]
    NotDownloadable { title: String },
    /// Two entries sharing a kind and a name are the ambiguity FR-025a makes a
    /// world's changes refuse, so a collection does not manufacture one.
    #[error("this collection already has a {kind} named \"{name}\"")]
    AlreadyHas { kind: String, name: String },
    #[error("an entry needs a kind and a name")]
    Unnamed,
    #[error("a collection needs a title")]
    Untitled,
    #[error("this collection has no such entry")]
    NoSuchEntry,
    #[error("this collection has no version {version} to go back to")]
    NoSuchVersion { version: i32 },
    #[error("an entry could not be stored as written: {0}")]
    Unstorable(String),
    #[error("database error: {0}")]
    Database(String),
}

impl From<diesel::result::Error> for CollectionError {
    fn from(e: diesel::result::Error) -> Self {
        CollectionError::Database(e.to_string())
    }
}

impl From<sqlx::Error> for CollectionError {
    fn from(e: sqlx::Error) -> Self {
        CollectionError::Database(e.to_string())
    }
}

/// Start a collection on this account's shelf (FR-007, FR-009).
///
/// `system_id` is taken as given; the resolver checks it against the
/// manifest, as an import's is.
pub fn create_collection(
    conn: &mut PgConnection,
    owner: Uuid,
    title: &str,
    system_id: &str,
) -> Result<Compendium, CollectionError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(CollectionError::Untitled);
    }
    Ok(diesel::insert_into(compendiums::table)
        .values((
            compendiums::id.eq(Uuid::now_v7()),
            compendiums::owner_user_id.eq(owner),
            compendiums::book_title.eq(title),
            compendiums::source_hash.eq(None::<String>),
            compendiums::system_id.eq(system_id),
            // Written here, for the reason `import_book` writes Uploaded: no
            // caller names origin, so no caller can name the wrong one.
            compendiums::origin.eq(ContentOrigin::Authored),
            compendiums::parser_version.eq(""),
            compendiums::page_count.eq(0),
            compendiums::silent_page_count.eq(0),
            compendiums::created_by.eq(owner),
            compendiums::updated_by.eq(owner),
        ))
        .returning(Compendium::as_select())
        .get_result(conn)?)
}

/// Write an entry into a collection (FR-007).
///
/// Refused for an imported book, for a kind and name the collection already
/// holds, and for an entry with no kind or name. The collection moves on a
/// version.
pub fn write_entry(
    conn: &mut PgConnection,
    caller: Uuid,
    collection_id: Uuid,
    kind: &str,
    name: &str,
    content: Content,
) -> Result<StoredEntry, CollectionError> {
    let collection = writable(conn, caller, collection_id)?;
    let (kind, name) = (kind.trim(), name.trim());
    if kind.is_empty() || name.is_empty() {
        return Err(CollectionError::Unnamed);
    }
    let (field_values, prose_text) = match content {
        Content::Fields(fields) => (
            serde_json::to_value(&fields)
                .map_err(|e| CollectionError::Unstorable(e.to_string()))?,
            None,
        ),
        Content::Prose(text) => (serde_json::json!({}), Some(text)),
    };

    conn.transaction(|conn| {
        let held: i64 = compendium_entries::table
            .filter(compendium_entries::compendium_id.eq(collection.id))
            .filter(compendium_entries::kind.eq(kind))
            .filter(compendium_entries::name.eq(name))
            .count()
            .get_result(conn)?;
        if held > 0 {
            return Err(CollectionError::AlreadyHas {
                kind: kind.to_string(),
                name: name.to_string(),
            });
        }
        versions::record(conn, collection.id, &format!("Wrote {kind} \"{name}\""))?;

        let entry = diesel::insert_into(compendium_entries::table)
            .values((
                compendium_entries::id.eq(Uuid::now_v7()),
                compendium_entries::compendium_id.eq(collection.id),
                compendium_entries::kind.eq(kind),
                compendium_entries::name.eq(name),
                compendium_entries::page.eq(None::<i32>),
                compendium_entries::field_values.eq(field_values),
                compendium_entries::prose_text.eq(prose_text),
            ))
            .returning(StoredEntry::as_select())
            .get_result(conn)?;
        next_version(conn, caller, collection.id)?;
        Ok(entry)
    })
}

/// Take an entry out of a collection. The collection moves on a version.
pub fn remove_entry(
    conn: &mut PgConnection,
    caller: Uuid,
    collection_id: Uuid,
    entry_id: Uuid,
) -> Result<(), CollectionError> {
    let collection = writable(conn, caller, collection_id)?;
    conn.transaction(|conn| {
        let named: Option<(String, String)> = compendium_entries::table
            .filter(compendium_entries::id.eq(entry_id))
            .filter(compendium_entries::compendium_id.eq(collection.id))
            .select((compendium_entries::kind, compendium_entries::name))
            .first(conn)
            .optional()?;
        let Some((kind, name)) = named else {
            return Err(CollectionError::NoSuchEntry);
        };
        versions::record(conn, collection.id, &format!("Took out {kind} \"{name}\""))?;
        let removed = diesel::delete(
            compendium_entries::table
                .filter(compendium_entries::id.eq(entry_id))
                .filter(compendium_entries::compendium_id.eq(collection.id)),
        )
        .execute(conn)?;
        if removed == 0 {
            return Err(CollectionError::NoSuchEntry);
        }
        next_version(conn, caller, collection.id)
    })
}

/// A collection as a file its owner can take away (FR-009a).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CollectionFile {
    /// What this file is, so something reading it later can tell.
    pub format: &'static str,
    pub format_version: u32,
    pub title: String,
    pub system_id: String,
    /// Which version of the collection this is a copy of.
    pub version: i32,
    pub entries: Vec<FileEntry>,
    /// FR-009c: anything left out because it was not authored, and why.
    /// Present even when empty, so "nothing was left out" is said rather than
    /// inferred from a missing key.
    pub excluded: Vec<ExcludedEntry>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub kind: String,
    pub name: String,
    pub field_values: serde_json::Value,
    pub prose_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedEntry {
    pub kind: String,
    pub name: String,
    pub reason: String,
}

/// The name this format goes by inside the file.
pub const FILE_FORMAT: &str = "thunderforge.collection";

/// What the owner's download of `collection_id` holds (FR-009a to FR-009c).
///
/// Refuses an imported book outright (FR-009b) — before any entry is read, so
/// a refused download reads nothing out of the book.
pub fn download(
    conn: &mut PgConnection,
    caller: Uuid,
    collection_id: Uuid,
) -> Result<CollectionFile, CollectionError> {
    require_account_owner(conn, caller, AccountOwned::Compendium(collection_id))?;
    let collection: Compendium = compendiums::table
        .filter(compendiums::id.eq(collection_id))
        .select(Compendium::as_select())
        .first(conn)?;
    if !collection.origin.may_be_shared() {
        return Err(CollectionError::NotDownloadable {
            title: collection.book_title,
        });
    }

    // Each entry with its own origin, asked of the database rather than
    // assumed from the collection's: the rule FR-009c states is per entry, and
    // it is enforced per entry so it still holds on the day an entry's origin
    // can differ from its collection's.
    let entries: Vec<(StoredEntry, ContentOrigin)> = compendium_entries::table
        .inner_join(compendiums::table)
        .filter(compendium_entries::compendium_id.eq(collection_id))
        .order((
            compendium_entries::kind.asc(),
            compendium_entries::name.asc(),
        ))
        .select((StoredEntry::as_select(), compendiums::origin))
        .load(conn)?;

    Ok(compose_file(&collection, entries))
}

/// Lay a collection and its entries out as a file, keeping only what may leave
/// the account (FR-009c). Pure, so the exclusion is testable for an entry the
/// database would not let exist today.
pub fn compose_file(
    collection: &Compendium,
    entries: Vec<(StoredEntry, ContentOrigin)>,
) -> CollectionFile {
    let (mut kept, mut excluded) = (Vec::new(), Vec::new());
    for (entry, origin) in entries {
        if origin.may_be_shared() {
            kept.push(FileEntry {
                kind: entry.kind,
                name: entry.name,
                field_values: entry.field_values,
                prose_text: entry.prose_text,
            });
        } else {
            excluded.push(ExcludedEntry {
                kind: entry.kind,
                name: entry.name,
                reason: "It came from a book read in, and a book read in stays with this account."
                    .to_string(),
            });
        }
    }
    CollectionFile {
        format: FILE_FORMAT,
        format_version: 1,
        title: collection.book_title.clone(),
        system_id: collection.system_id.clone(),
        version: collection.base_version,
        entries: kept,
        excluded,
    }
}

/// The caller's collection, refused if it is an imported book.
fn writable(
    conn: &mut PgConnection,
    caller: Uuid,
    collection_id: Uuid,
) -> Result<Compendium, CollectionError> {
    require_account_owner(conn, caller, AccountOwned::Compendium(collection_id))?;
    let collection: Compendium = compendiums::table
        .filter(compendiums::id.eq(collection_id))
        .select(Compendium::as_select())
        .first(conn)?;
    if collection.origin != ContentOrigin::Authored {
        return Err(CollectionError::ImportedBook {
            title: collection.book_title,
        });
    }
    Ok(collection)
}

/// Recount the collection's entries and move it on a version.
///
/// Every caller has [`versions::record`]ed the version it replaces first.
pub(crate) fn next_version(
    conn: &mut PgConnection,
    caller: Uuid,
    collection_id: Uuid,
) -> Result<(), CollectionError> {
    let kinds: Vec<String> = compendium_entries::table
        .filter(compendium_entries::compendium_id.eq(collection_id))
        .select(compendium_entries::kind)
        .load(conn)?;
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for kind in kinds {
        *counts.entry(kind).or_default() += 1;
    }
    diesel::update(compendiums::table.filter(compendiums::id.eq(collection_id)))
        .set((
            compendiums::entry_counts.eq(serde_json::json!(counts)),
            compendiums::base_version.eq(compendiums::base_version + 1),
            compendiums::updated_by.eq(caller),
            compendiums::updated_at.eq(diesel::dsl::now),
        ))
        .execute(conn)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Spec 109: the same functions through sqlx. The Diesel originals above stay
// while callers outside this module's area still use them (T035 removes them).
// ---------------------------------------------------------------------------

/// [`create_collection`] through sqlx.
pub async fn create_collection_pg(
    conn: &mut sqlx::PgConnection,
    owner: Uuid,
    title: &str,
    system_id: &str,
) -> Result<Compendium, CollectionError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(CollectionError::Untitled);
    }
    Ok(sqlx::query_as!(
        Compendium,
        r#"INSERT INTO compendiums (id, owner_user_id, book_title, source_hash, system_id,
                                    origin, parser_version, page_count, silent_page_count,
                                    created_by, updated_by)
           VALUES ($1, $2, $3, NULL, $4, $5, '', 0, 0, $2, $2)
           RETURNING id, owner_user_id, book_title, source_hash, system_id,
                     origin AS "origin: ContentOrigin", parser_version, page_count,
                     silent_page_count, entry_counts, created_by, updated_by,
                     created_at, updated_at, base_version"#,
        Uuid::now_v7(),
        owner,
        title,
        system_id,
        // Written here, for the reason `import_book` writes Uploaded.
        ContentOrigin::Authored as ContentOrigin,
    )
    .fetch_one(&mut *conn)
    .await?)
}

/// [`write_entry`] through sqlx.
pub async fn write_entry_pg(
    conn: &mut sqlx::PgConnection,
    caller: Uuid,
    collection_id: Uuid,
    kind: &str,
    name: &str,
    content: Content,
) -> Result<StoredEntry, CollectionError> {
    use sqlx::Connection as _;
    let collection = writable_pg(conn, caller, collection_id).await?;
    let (kind, name) = (kind.trim(), name.trim());
    if kind.is_empty() || name.is_empty() {
        return Err(CollectionError::Unnamed);
    }
    let (field_values, prose_text) = match content {
        Content::Fields(fields) => (
            serde_json::to_value(&fields)
                .map_err(|e| CollectionError::Unstorable(e.to_string()))?,
            None,
        ),
        Content::Prose(text) => (serde_json::json!({}), Some(text)),
    };

    let mut tx = conn.begin().await?;
    let held = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM compendium_entries
           WHERE compendium_id = $1 AND kind = $2 AND name = $3"#,
        collection.id,
        kind,
        name,
    )
    .fetch_one(&mut *tx)
    .await?;
    if held > 0 {
        return Err(CollectionError::AlreadyHas {
            kind: kind.to_string(),
            name: name.to_string(),
        });
    }
    versions::record_pg(&mut tx, collection.id, &format!("Wrote {kind} \"{name}\"")).await?;

    let entry = sqlx::query_as!(
        StoredEntry,
        "INSERT INTO compendium_entries (id, compendium_id, kind, name, page, field_values,
                                         prose_text)
         VALUES ($1, $2, $3, $4, NULL, $5, $6)
         RETURNING id, compendium_id, kind, name, name_uncertain, page, field_values,
                   prose_text, suspect, extras, created_at",
        Uuid::now_v7(),
        collection.id,
        kind,
        name,
        field_values,
        prose_text,
    )
    .fetch_one(&mut *tx)
    .await?;
    next_version_pg(&mut tx, caller, collection.id).await?;
    tx.commit().await?;
    Ok(entry)
}

/// [`remove_entry`] through sqlx.
pub async fn remove_entry_pg(
    conn: &mut sqlx::PgConnection,
    caller: Uuid,
    collection_id: Uuid,
    entry_id: Uuid,
) -> Result<(), CollectionError> {
    use sqlx::Connection as _;
    let collection = writable_pg(conn, caller, collection_id).await?;
    let mut tx = conn.begin().await?;
    let named = sqlx::query!(
        "SELECT kind, name FROM compendium_entries
         WHERE id = $1 AND compendium_id = $2 LIMIT 1",
        entry_id,
        collection.id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(named) = named else {
        return Err(CollectionError::NoSuchEntry);
    };
    let (kind, name) = (named.kind, named.name);
    versions::record_pg(
        &mut tx,
        collection.id,
        &format!("Took out {kind} \"{name}\""),
    )
    .await?;
    let removed = sqlx::query!(
        "DELETE FROM compendium_entries WHERE id = $1 AND compendium_id = $2",
        entry_id,
        collection.id,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if removed == 0 {
        return Err(CollectionError::NoSuchEntry);
    }
    next_version_pg(&mut tx, caller, collection.id).await?;
    tx.commit().await?;
    Ok(())
}

/// [`download`] through sqlx.
pub async fn download_pg(
    conn: &mut sqlx::PgConnection,
    caller: Uuid,
    collection_id: Uuid,
) -> Result<CollectionFile, CollectionError> {
    require_account_owner_pg(conn, caller, AccountOwned::Compendium(collection_id)).await?;
    let collection = compendium_by_id_pg(conn, collection_id).await?;
    if !collection.origin.may_be_shared() {
        return Err(CollectionError::NotDownloadable {
            title: collection.book_title,
        });
    }

    // Each entry with its own origin, as the original asks.
    let entries = sqlx::query!(
        r#"SELECT e.id, e.compendium_id, e.kind, e.name, e.name_uncertain, e.page,
                  e.field_values, e.prose_text, e.suspect, e.extras, e.created_at,
                  c.origin AS "origin: ContentOrigin"
           FROM compendium_entries e JOIN compendiums c ON c.id = e.compendium_id
           WHERE e.compendium_id = $1
           ORDER BY e.kind ASC, e.name ASC"#,
        collection_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| {
        (
            StoredEntry {
                id: row.id,
                compendium_id: row.compendium_id,
                kind: row.kind,
                name: row.name,
                name_uncertain: row.name_uncertain,
                page: row.page,
                field_values: row.field_values,
                prose_text: row.prose_text,
                suspect: row.suspect,
                extras: row.extras,
                created_at: row.created_at,
            },
            row.origin,
        )
    })
    .collect();

    Ok(compose_file(&collection, entries))
}

/// [`writable`] through sqlx.
async fn writable_pg(
    conn: &mut sqlx::PgConnection,
    caller: Uuid,
    collection_id: Uuid,
) -> Result<Compendium, CollectionError> {
    require_account_owner_pg(conn, caller, AccountOwned::Compendium(collection_id)).await?;
    let collection = compendium_by_id_pg(conn, collection_id).await?;
    if collection.origin != ContentOrigin::Authored {
        return Err(CollectionError::ImportedBook {
            title: collection.book_title,
        });
    }
    Ok(collection)
}

/// [`next_version`] through sqlx.
pub(crate) async fn next_version_pg(
    conn: &mut sqlx::PgConnection,
    caller: Uuid,
    collection_id: Uuid,
) -> Result<(), CollectionError> {
    let kinds = sqlx::query_scalar!(
        "SELECT kind FROM compendium_entries WHERE compendium_id = $1",
        collection_id
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for kind in kinds {
        *counts.entry(kind).or_default() += 1;
    }
    sqlx::query!(
        "UPDATE compendiums
         SET entry_counts = $2, base_version = base_version + 1, updated_by = $3,
             updated_at = now()
         WHERE id = $1",
        collection_id,
        serde_json::json!(counts),
        caller,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
#[path = "collections_tests.rs"]
mod tests;
