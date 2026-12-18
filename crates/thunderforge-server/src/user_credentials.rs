//! Credentials people bring for other services (spec 118 FR-110 to FR-124,
//! ADR-125 sections 3 and 5): one table, sealed by the application, readable
//! only by a transaction that said whom it acts for.
//!
//! Every function here opens its own transaction with [`begin_as`], and every
//! query also names the owner in its `WHERE` clause: row-level security is
//! the second guard, not the only one. The value goes in and, for the job
//! that uses it, comes out as a [`SecretString`]; callers outside the server
//! only ever see [`CredentialMeta`].

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::secret_sealer::{Binding, SealError, SecretSealer, SecretString, masked_hint};

/// A D&D Beyond `CobaltSession` cookie (spec 118).
pub const DNDBEYOND_SESSION: &str = "dndbeyond_session";

/// What may be said about a stored credential: never its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialMeta {
    pub kind: String,
    pub hint: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub refused_at: Option<DateTime<Utc>>,
}

#[derive(Debug)]
pub enum CredentialError {
    Db(sqlx::Error),
    Seal(SealError),
}

impl std::fmt::Display for CredentialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CredentialError::Db(_) => f.write_str("the credential store is unavailable"),
            CredentialError::Seal(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CredentialError {}

impl From<sqlx::Error> for CredentialError {
    fn from(e: sqlx::Error) -> Self {
        CredentialError::Db(e)
    }
}

impl From<SealError> for CredentialError {
    fn from(e: SealError) -> Self {
        CredentialError::Seal(e)
    }
}

/// A transaction acting for `user_id`: `app.current_user_id` is set locally,
/// so it ends with the transaction and a pooled connection never carries it
/// into the next request.
///
/// The same shape as `mbr-store-postgres`'s `PgStore::begin_as`, kept local:
/// `PgStore` owns its own pool (we have the server's `PgPool`), and that
/// crate turns on sqlx's `tls-rustls-aws-lc-rs` where the server builds sqlx
/// with `tls-rustls-ring`, a second TLS backend for one `set_config`.
pub async fn begin_as(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    set_current_user(&mut tx, user_id).await?;
    Ok(tx)
}

/// Say whom an open transaction acts for.
pub async fn set_current_user(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "SELECT set_config('app.current_user_id', $1, true)",
        user_id.to_string()
    )
    .fetch_one(conn)
    .await?;
    Ok(())
}

/// Save or replace a credential. Returns only its metadata.
pub async fn save(
    pool: &PgPool,
    sealer: &dyn SecretSealer,
    user_id: Uuid,
    kind: &str,
    value: &SecretString,
) -> Result<CredentialMeta, CredentialError> {
    let sealed = sealer.seal(&Binding::credential(kind, user_id), value)?;
    let hint = masked_hint(value);
    let mut tx = begin_as(pool, user_id).await?;
    let row = save_in(&mut tx, user_id, kind, &sealed, &hint).await?;
    tx.commit().await?;
    Ok(row)
}

pub(crate) async fn save_in(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    kind: &str,
    sealed: &[u8],
    hint: &str,
) -> Result<CredentialMeta, sqlx::Error> {
    sqlx::query_as!(
        CredentialMeta,
        "INSERT INTO user_credentials (user_id, kind, sealed, hint)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id, kind) DO UPDATE
            SET sealed = EXCLUDED.sealed, hint = EXCLUDED.hint, created_at = now(),
                last_used_at = NULL, refused_at = NULL
         RETURNING kind, hint, created_at, last_used_at, refused_at",
        user_id,
        kind,
        sealed,
        hint
    )
    .fetch_one(conn)
    .await
}

/// Whether a credential is stored, and what may be said about it.
pub async fn meta(
    pool: &PgPool,
    user_id: Uuid,
    kind: &str,
) -> Result<Option<CredentialMeta>, sqlx::Error> {
    let mut tx = begin_as(pool, user_id).await?;
    let row = meta_in(&mut tx, user_id, kind).await?;
    tx.commit().await?;
    Ok(row)
}

pub(crate) async fn meta_in(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    kind: &str,
) -> Result<Option<CredentialMeta>, sqlx::Error> {
    sqlx::query_as!(
        CredentialMeta,
        "SELECT kind, hint, created_at, last_used_at, refused_at
         FROM user_credentials WHERE user_id = $1 AND kind = $2",
        user_id,
        kind
    )
    .fetch_optional(conn)
    .await
}

/// Every credential a person has stored, for the data export (FR-121).
pub async fn list_meta(pool: &PgPool, user_id: Uuid) -> Result<Vec<CredentialMeta>, sqlx::Error> {
    let mut tx = begin_as(pool, user_id).await?;
    let rows = sqlx::query_as!(
        CredentialMeta,
        "SELECT kind, hint, created_at, last_used_at, refused_at
         FROM user_credentials WHERE user_id = $1 ORDER BY kind",
        user_id
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(rows)
}

/// Open a credential for the job that uses it, and note that it was used.
/// `None` when there is none, or it was refused and not saved again since.
pub async fn take_for_use(
    pool: &PgPool,
    sealer: &dyn SecretSealer,
    user_id: Uuid,
    kind: &str,
) -> Result<Option<SecretString>, CredentialError> {
    let mut tx = begin_as(pool, user_id).await?;
    let sealed = sqlx::query_scalar!(
        "UPDATE user_credentials SET last_used_at = now()
         WHERE user_id = $1 AND kind = $2 AND refused_at IS NULL
         RETURNING sealed",
        user_id,
        kind
    )
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    match sealed {
        Some(blob) => Ok(Some(
            sealer.open(&Binding::credential(kind, user_id), &blob)?,
        )),
        None => Ok(None),
    }
}

/// D&D Beyond refused it (FR-123): kept, marked, and not used again until
/// its owner saves a new one.
pub async fn mark_refused(pool: &PgPool, user_id: Uuid, kind: &str) -> Result<(), sqlx::Error> {
    let mut tx = begin_as(pool, user_id).await?;
    sqlx::query!(
        "UPDATE user_credentials SET refused_at = now() WHERE user_id = $1 AND kind = $2",
        user_id,
        kind
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Remove a credential. Whether there was one.
pub async fn delete(pool: &PgPool, user_id: Uuid, kind: &str) -> Result<bool, sqlx::Error> {
    let mut tx = begin_as(pool, user_id).await?;
    let gone = delete_in(&mut tx, user_id, kind).await?;
    tx.commit().await?;
    Ok(gone)
}

/// [`delete`] inside a transaction the caller holds, which must already act
/// for `user_id` ([`set_current_user`]).
pub async fn delete_in(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    kind: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "DELETE FROM user_credentials WHERE user_id = $1 AND kind = $2",
        user_id,
        kind
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() > 0)
}

#[cfg(test)]
#[path = "user_credentials_tests.rs"]
mod tests;
