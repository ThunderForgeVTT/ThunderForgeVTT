//! Worker keys (research R2): what a person's local AI suite signs in with.
//!
//! 32 random bytes shown once as `tfai_<base64url>`, stored as SHA-256, at
//! most five unrevoked per person. A key authorizes only the worker routes,
//! and only for its owner's jobs: no other route accepts it, because no
//! other route reads it.

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use super::CONNECTED_WITHIN;
use super::jobs;
use crate::mcp::oauth::tokens::{hash_secret, new_secret};
use thunderforge_imagegen::protocol::KEY_PREFIX;

/// Most unrevoked keys one person may hold.
pub const MAX_KEYS: i64 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub reported_model_label: Option<String>,
    pub reported_version: Option<String>,
    /// Spec 116: `honoured` | `ignored`; NULL: not said.
    pub reported_negative_prompt: Option<String>,
    /// Spec 129: `supported` | `unsupported`; NULL: not said.
    pub reported_references: Option<String>,
    pub capacity: i16,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl KeyRow {
    pub fn connected(&self, now: DateTime<Utc>) -> bool {
        self.revoked_at.is_none()
            && self
                .last_seen_at
                .is_some_and(|t| t > now - CONNECTED_WITHIN)
    }
}

/// Why a key was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateRefusal {
    BadName,
    TooMany,
    NameTaken,
}

impl CreateRefusal {
    pub fn code(&self) -> &'static str {
        match self {
            CreateRefusal::BadName => "BAD_NAME",
            CreateRefusal::TooMany => "TOO_MANY_KEYS",
            CreateRefusal::NameTaken => "NAME_TAKEN",
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            CreateRefusal::BadName => "Name the generator, in 1 to 60 characters",
            CreateRefusal::TooMany => {
                "You have five generators connected already: revoke one first"
            }
            CreateRefusal::NameTaken => "You already have a generator with that name",
        }
    }
}

/// Makes a key for `user_id`. The secret is returned once and not kept.
pub async fn create(
    conn: &mut PgConnection,
    user_id: Uuid,
    name: &str,
) -> Result<Result<(KeyRow, String), CreateRefusal>, sqlx::Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Ok(Err(CreateRefusal::BadName));
    }
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    // One person's key creations, one at a time: the count then holds.
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended('local_ai_keys:' || $1::text, 0))",
        user_id.to_string()
    )
    .execute(&mut *tx)
    .await?;
    let live = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM local_ai_keys WHERE user_id = $1 AND revoked_at IS NULL"#,
        user_id
    )
    .fetch_one(&mut *tx)
    .await?;
    if live >= MAX_KEYS {
        return Ok(Err(CreateRefusal::TooMany));
    }
    let taken = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM local_ai_keys
             WHERE user_id = $1 AND revoked_at IS NULL AND lower(name) = lower($2)) AS "taken!""#,
        user_id,
        name
    )
    .fetch_one(&mut *tx)
    .await?;
    if taken {
        return Ok(Err(CreateRefusal::NameTaken));
    }
    let secret = format!("{KEY_PREFIX}{}", new_secret());
    let row = sqlx::query_as!(
        KeyRow,
        "INSERT INTO local_ai_keys (id, user_id, name, token_hash, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $2, $2)
         RETURNING id, user_id, name, reported_model_label, reported_version,
                   reported_negative_prompt, reported_references, capacity, last_seen_at, revoked_at, created_at",
        Uuid::now_v7(),
        user_id,
        name,
        hash_secret(&secret),
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Ok((row, secret)))
}

/// A person's unrevoked keys, newest first.
pub async fn list(conn: &mut PgConnection, user_id: Uuid) -> Result<Vec<KeyRow>, sqlx::Error> {
    sqlx::query_as!(
        KeyRow,
        "SELECT id, user_id, name, reported_model_label, reported_version,
                reported_negative_prompt, reported_references, capacity, last_seen_at, revoked_at, created_at
         FROM local_ai_keys WHERE user_id = $1 AND revoked_at IS NULL
         ORDER BY created_at DESC",
        user_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// Every unrevoked key on the instance, with its owner's name, for the
/// administrator's view. Never a secret.
pub async fn list_all(conn: &mut PgConnection) -> Result<Vec<(KeyRow, String)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT k.id, k.user_id, k.name, k.reported_model_label, k.reported_version,
                k.reported_negative_prompt, k.reported_references, k.capacity, k.last_seen_at,
                k.revoked_at, k.created_at, u.username
         FROM local_ai_keys k JOIN users u ON u.id = k.user_id
         WHERE k.revoked_at IS NULL
         ORDER BY k.last_seen_at DESC NULLS LAST, k.created_at DESC
         LIMIT 200"
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                KeyRow {
                    id: r.id,
                    user_id: r.user_id,
                    name: r.name,
                    reported_model_label: r.reported_model_label,
                    reported_version: r.reported_version,
                    reported_negative_prompt: r.reported_negative_prompt,
                    reported_references: r.reported_references,
                    capacity: r.capacity,
                    last_seen_at: r.last_seen_at,
                    revoked_at: r.revoked_at,
                    created_at: r.created_at,
                },
                r.username,
            )
        })
        .collect())
}

/// Revokes one of `user_id`'s keys; its running jobs end as interrupted
/// (not counted). Returns the ids of the jobs that ended, or `None` when
/// the key is not theirs or already revoked.
pub async fn revoke(
    conn: &mut PgConnection,
    user_id: Uuid,
    key_id: Uuid,
) -> Result<Option<Vec<Uuid>>, sqlx::Error> {
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let revoked = sqlx::query!(
        "UPDATE local_ai_keys SET revoked_at = now(), updated_at = now(), updated_by = $2
         WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
        key_id,
        user_id
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if revoked == 0 {
        return Ok(None);
    }
    let ended = sqlx::query_scalar!(
        "UPDATE image_generation_jobs
         SET state = $2, reason_code = 'worker_silent',
             reason_message = 'The generator was disconnected', counts_against_limit = false,
             finished_at = now(), updated_at = now()
         WHERE local_ai_key_id = $1 AND state = 'running'
         RETURNING id",
        key_id,
        jobs::INTERRUPTED,
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(ended))
}

/// Spec 124 (R7): every unrevoked key of `user_id` ends, as a revoke does:
/// their running jobs end as interrupted, saying why. The ids of the jobs
/// that ended.
pub async fn revoke_all_for(
    conn: &mut PgConnection,
    user_id: Uuid,
    why: &str,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let keys = sqlx::query_scalar!(
        "UPDATE local_ai_keys SET revoked_at = now(), updated_at = now()
         WHERE user_id = $1 AND revoked_at IS NULL
         RETURNING id",
        user_id
    )
    .fetch_all(&mut *conn)
    .await?;
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar!(
        "UPDATE image_generation_jobs
         SET state = $2, reason_code = 'worker_silent', reason_message = $3,
             counts_against_limit = false, finished_at = now(), updated_at = now()
         WHERE local_ai_key_id = ANY($1) AND state = 'running'
         RETURNING id",
        &keys,
        jobs::INTERRUPTED,
        why,
    )
    .fetch_all(&mut *conn)
    .await
}

/// The key a bearer secret names, if it is known and unrevoked and its owner
/// is not disabled; marks it seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bearer {
    pub key_id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub capacity: i16,
    pub model_label: Option<String>,
    pub workflow_fingerprint: Option<String>,
    /// Spec 116: what its model does with "leave out" text, as last said.
    pub negative_prompt: Option<String>,
}

pub async fn authenticate(
    conn: &mut PgConnection,
    secret: &str,
) -> Result<Option<Bearer>, sqlx::Error> {
    if !secret.starts_with(KEY_PREFIX) {
        return Ok(None);
    }
    // Spec 124 (R7): a disabled owner's key is refused like a revoked one.
    let row = sqlx::query!(
        "UPDATE local_ai_keys k SET last_seen_at = now()
         WHERE k.token_hash = $1 AND k.revoked_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM account_terminations t
                           WHERE t.account_id = k.user_id AND t.closed_at IS NULL
                             AND t.disables_account = true)
         RETURNING k.id, k.user_id, k.name, k.capacity, k.reported_model_label,
                   k.reported_workflow_fingerprint, k.reported_negative_prompt",
        hash_secret(secret)
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|r| Bearer {
        key_id: r.id,
        user_id: r.user_id,
        name: r.name,
        capacity: r.capacity,
        model_label: r.reported_model_label,
        workflow_fingerprint: r.reported_workflow_fingerprint,
        negative_prompt: r.reported_negative_prompt,
    }))
}

/// Whether one of `user_id`'s keys is connected now.
pub async fn any_connected(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM local_ai_keys
             WHERE user_id = $1 AND revoked_at IS NULL
               AND last_seen_at > now() - make_interval(secs => $2)) AS "any!""#,
        user_id,
        CONNECTED_WITHIN.num_seconds() as f64
    )
    .fetch_one(&mut *conn)
    .await
}

/// The model label a person's most recently seen connected key reported.
pub async fn connected_model(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT reported_model_label FROM local_ai_keys
         WHERE user_id = $1 AND revoked_at IS NULL
           AND last_seen_at > now() - make_interval(secs => $2)
         ORDER BY last_seen_at DESC LIMIT 1",
        user_id,
        CONNECTED_WITHIN.num_seconds() as f64
    )
    .fetch_optional(&mut *conn)
    .await
    .map(Option::flatten)
}

/// Spec 116: what each of a person's connected keys last said about "leave
/// out" text (NULL: not said), for [`super::prompt_guidance::combine`].
pub async fn connected_negative_prompts(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Option<String>>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT reported_negative_prompt FROM local_ai_keys
         WHERE user_id = $1 AND revoked_at IS NULL
           AND last_seen_at > now() - make_interval(secs => $2)",
        user_id,
        CONNECTED_WITHIN.num_seconds() as f64
    )
    .fetch_all(&mut *conn)
    .await
}

/// Spec 129: what each of a person's connected keys last said about
/// reference pictures, for [`super::reference_support::combine`].
pub async fn connected_references(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Option<String>>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT reported_references FROM local_ai_keys
         WHERE user_id = $1 AND revoked_at IS NULL
           AND last_seen_at > now() - make_interval(secs => $2)",
        user_id,
        CONNECTED_WITHIN.num_seconds() as f64
    )
    .fetch_all(&mut *conn)
    .await
}
