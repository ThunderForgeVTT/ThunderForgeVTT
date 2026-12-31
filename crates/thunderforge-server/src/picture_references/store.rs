//! Approved pictures (data-model.md, `picture_reference_versions`).
//!
//! A new picture supersedes the current one for later requests only; a job
//! already asked for keeps the version it named. Removing one deletes its
//! stored object at once. Several versions may name one object (research
//! R8), so an object goes only when no version still has it.
//!
//! Nothing here checks who asks: [`super::may_change_sheet`] and
//! [`super::may_change_views`] do, before.

use async_graphql::Result as GraphQLResult;
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use super::depicted::Depicted;
use super::{MAX_NAME, MAX_SUBJECT, MAX_VIEWS, MAX_WORDS, PLACE_KIND, database, refusal, text};
use crate::state::AppState;
use crate::storage::rustfs::{self, RustFsConfig};
use crate::storage::transcode::transcode_to_webp;

/// Most objects one sweep deletes.
const SWEEP_BATCH: i64 = 100;

/// What a picture is approved for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// A character's sheet, with its short description and whether that is
    /// a woman, a man or something else; none keeps the sheet's own answer.
    Sheet {
        actor_id: Uuid,
        subject: String,
        depicted: Option<Depicted>,
    },
    /// One of a location's views.
    View { view_id: Uuid },
}

/// One approved picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub id: Uuid,
    pub version: i32,
    pub width: i32,
    pub height: i32,
}

/// A picture already in the object store, not yet in a row.
struct Stored {
    object_key: String,
    width: i32,
    height: i32,
    byte_size: i32,
}

/// Where approved pictures are kept. `storage::rustfs` may delete here.
pub const PREFIX: &str = "picture-references/";

fn object_key() -> String {
    format!("{PREFIX}{}", Uuid::now_v7())
}

/// Stores `bytes` as the owner's new current picture. `words` are what it
/// was generated from, none for an upload; a view takes them as its own.
pub async fn approve(
    state: &AppState,
    owner: &Owner,
    words: Option<&str>,
    bytes: Vec<u8>,
    by: Uuid,
) -> GraphQLResult<Version> {
    let words = words.map(|w| text("The words", w, MAX_WORDS)).transpose()?;
    if let Owner::Sheet { subject, .. } = owner {
        text("The short description", subject, MAX_SUBJECT)?;
    }
    let picture = crate::resilience::blocking::decode(bytes, transcode_to_webp)
        .await
        .map_err(|e| refusal("UNUSABLE_PICTURE", e.to_string()))?
        .map_err(|e| refusal("UNUSABLE_PICTURE", e.to_string()))?;
    let stored = Stored {
        object_key: object_key(),
        width: picture.width as i32,
        height: picture.height as i32,
        byte_size: picture.webp_bytes.len() as i32,
    };
    let cfg = RustFsConfig::resolve(state).await;
    rustfs::write_object(&cfg, &stored.object_key, picture.webp_bytes, "image/webp")
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "picture reference: could not be stored");
            refusal("STORAGE", "The picture could not be stored. Try again.")
        })?;

    let saved = async {
        let mut conn = crate::db::acquire(&state.pg).await?;
        save(&mut conn, owner, words.as_deref(), &stored, by).await
    }
    .await;
    match saved {
        Ok(Some(version)) => Ok(version),
        // The character or view went while its picture was being stored.
        Ok(None) => {
            forget(&cfg, &stored.object_key).await;
            Err(refusal("NOT_FOUND", "Not found"))
        }
        Err(e) => {
            forget(&cfg, &stored.object_key).await;
            Err(database(e))
        }
    }
}

async fn forget(cfg: &RustFsConfig, key: &str) {
    if let Err(e) = rustfs::delete_object(cfg, key).await {
        tracing::warn!(error = %e, "picture reference: an unused object was left behind");
    }
}

/// Writes what a sheet says its character is, making the sheet's row if there
/// is none. Without an answer, the one it has stays.
pub(super) async fn describe(
    conn: &mut PgConnection,
    actor_id: Uuid,
    subject: &str,
    depicted: Option<&Depicted>,
    by: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO actor_reference_sheets AS s
             (actor_id, subject, depicted_as, depicted_words, created_by, updated_by)
         VALUES ($1, $2, $4, $5, $3, $3)
         ON CONFLICT (actor_id) DO UPDATE
         SET subject = $2,
             depicted_as = COALESCE($4, s.depicted_as),
             depicted_words = CASE WHEN $4 IS NULL THEN s.depicted_words ELSE $5 END,
             updated_by = $3, updated_at = now()",
        actor_id,
        subject,
        by,
        depicted.map(|d| d.depicted_as.as_str()),
        depicted.and_then(|d| d.words.as_deref())
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// The rows of one approval, in one transaction. The owner's row is held
/// throughout, so two approvals take turns and get different numbers.
async fn save(
    conn: &mut PgConnection,
    owner: &Owner,
    words: Option<&str>,
    stored: &Stored,
    by: Uuid,
) -> Result<Option<Version>, sqlx::Error> {
    let mut tx = conn.begin().await?;
    let (world_id, actor_id, view_id, subject) = match owner {
        Owner::Sheet {
            actor_id,
            subject,
            depicted,
        } => {
            let subject = subject.trim();
            // FOR KEY SHARE: the character cannot go before its row is in.
            let world = sqlx::query_scalar!(
                "SELECT world_id FROM world_actors WHERE id = $1 FOR KEY SHARE",
                actor_id
            )
            .fetch_optional(&mut *tx)
            .await?;
            let Some(world) = world else {
                return Ok(None);
            };
            describe(&mut tx, *actor_id, subject, depicted.as_ref(), by).await?;
            (world, Some(*actor_id), None, Some(subject))
        }
        Owner::View { view_id } => {
            let world = sqlx::query_scalar!(
                "SELECT e.world_id FROM lore_place_views v
                 JOIN world_lore_entries e ON e.id = v.lore_entry_id
                 WHERE v.id = $1 FOR UPDATE OF v",
                view_id
            )
            .fetch_optional(&mut *tx)
            .await?;
            let Some(world) = world else {
                return Ok(None);
            };
            (world, None, Some(*view_id), None)
        }
    };
    sqlx::query!(
        "UPDATE picture_reference_versions
         SET superseded_at = now(), updated_by = $3, updated_at = now()
         WHERE (actor_id = $1 OR view_id = $2)
           AND superseded_at IS NULL AND removed_at IS NULL",
        actor_id,
        view_id,
        by
    )
    .execute(&mut *tx)
    .await?;
    let id = Uuid::now_v7();
    let version = sqlx::query_scalar!(
        r#"INSERT INTO picture_reference_versions
               (id, world_id, actor_id, view_id, version, object_key, width, height, byte_size,
                subject, words, created_by, updated_by)
           SELECT $1, $2, $3, $4, COALESCE(max(version), 0) + 1, $5, $6, $7, $8, $9, $10, $11, $11
           FROM picture_reference_versions WHERE actor_id = $3 OR view_id = $4
           RETURNING version"#,
        id,
        world_id,
        actor_id,
        view_id,
        stored.object_key,
        stored.width,
        stored.height,
        stored.byte_size,
        subject,
        words,
        by
    )
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE actor_reference_sheets SET current_version_id = $2 WHERE actor_id = $1",
        actor_id,
        id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE lore_place_views
         SET current_version_id = $2, words = COALESCE($3, words), updated_by = $4,
             updated_at = now()
         WHERE id = $1",
        view_id,
        id,
        words,
        by
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(Version {
        id,
        version,
        width: stored.width,
        height: stored.height,
    }))
}

/// Removes a character's sheet: every version of it, so that a waiting job
/// asked with an older one ends too. The short description stays. False when
/// there was none.
pub async fn remove_sheet(state: &AppState, actor_id: Uuid, by: Uuid) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let removed = async {
        let mut tx = conn.begin().await?;
        // The sheet's row first, as an approval takes it.
        let had = sqlx::query_scalar!(
            "SELECT current_version_id FROM actor_reference_sheets WHERE actor_id = $1 FOR UPDATE",
            actor_id
        )
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
        sqlx::query!(
            "WITH gone AS (
               UPDATE picture_reference_versions v
               SET removed_at = now(), object_deleted_at = now(), updated_by = $2,
                   updated_at = now()
               FROM picture_reference_versions old
               WHERE v.id = old.id AND v.actor_id = $1 AND v.removed_at IS NULL
               RETURNING v.object_key, old.object_deleted_at AS was
             )
             INSERT INTO picture_reference_orphans (object_key)
             SELECT DISTINCT object_key FROM gone WHERE was IS NULL
             ON CONFLICT DO NOTHING",
            actor_id,
            by
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE actor_reference_sheets
             SET current_version_id = NULL, updated_by = $2, updated_at = now()
             WHERE actor_id = $1",
            actor_id,
            by
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(had.is_some())
    }
    .await
    .map_err(database)?;
    drop(conn);
    delete_orphans(state).await.map_err(database)?;
    Ok(removed)
}

/// Removes a view and its pictures. Jobs that named them keep the number of
/// the version, and say that it was removed.
pub async fn remove_view(state: &AppState, view_id: Uuid) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let removed = sqlx::query!("DELETE FROM lore_place_views WHERE id = $1", view_id)
        .execute(&mut *conn)
        .await
        .map_err(database)?
        .rows_affected()
        > 0;
    drop(conn);
    delete_orphans(state).await.map_err(database)?;
    Ok(removed)
}

/// Adds a view, last. For someone who may edit the entry.
pub async fn add_view(
    conn: &mut PgConnection,
    lore_entry_id: Uuid,
    name: &str,
    words: &str,
    by: Uuid,
) -> GraphQLResult<Uuid> {
    let name = text("The name", name, MAX_NAME)?;
    let words = text("The words", words, MAX_WORDS)?;
    let mut tx = conn.begin().await.map_err(database)?;
    // Held, so that two people adding a twelfth view take turns.
    let entry_kind = sqlx::query_scalar!(
        "SELECT kind FROM world_lore_entries WHERE id = $1 FOR UPDATE",
        lore_entry_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?;
    if entry_kind.flatten().as_deref() != Some(PLACE_KIND) {
        return Err(refusal("NOT_A_PLACE", "Only a location can have views"));
    }
    let there = sqlx::query!(
        r#"SELECT count(*) AS "n!", COALESCE(max(position) + 1, 0) AS "next!"
           FROM lore_place_views WHERE lore_entry_id = $1"#,
        lore_entry_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(database)?;
    if there.n >= MAX_VIEWS {
        return Err(refusal(
            "TOO_MANY_VIEWS",
            format!("A location can have at most {MAX_VIEWS} views"),
        ));
    }
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO lore_place_views
             (id, lore_entry_id, name, words, position, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $6)",
        id,
        lore_entry_id,
        name,
        words,
        there.next,
        by
    )
    .execute(&mut *tx)
    .await
    .map_err(named_twice)?;
    tx.commit().await.map_err(database)?;
    Ok(id)
}

/// Renames a view and changes its words.
pub async fn reword_view(
    conn: &mut PgConnection,
    view_id: Uuid,
    name: &str,
    words: &str,
    by: Uuid,
) -> GraphQLResult<()> {
    let name = text("The name", name, MAX_NAME)?;
    let words = text("The words", words, MAX_WORDS)?;
    sqlx::query!(
        "UPDATE lore_place_views
         SET name = $2, words = $3, updated_by = $4, updated_at = now() WHERE id = $1",
        view_id,
        name,
        words,
        by
    )
    .execute(conn)
    .await
    .map_err(named_twice)?;
    Ok(())
}

/// Puts an entry's views in the order of `ids`, which must name each once.
pub async fn reorder_views(
    conn: &mut PgConnection,
    lore_entry_id: Uuid,
    ids: &[Uuid],
    by: Uuid,
) -> GraphQLResult<()> {
    let mut tx = conn.begin().await.map_err(database)?;
    // Held as an addition holds it: nothing joins the list meanwhile.
    sqlx::query_scalar!(
        "SELECT id FROM world_lore_entries WHERE id = $1 FOR UPDATE",
        lore_entry_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?;
    let mut there = sqlx::query_scalar!(
        "SELECT id FROM lore_place_views WHERE lore_entry_id = $1",
        lore_entry_id
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(database)?;
    let mut asked = ids.to_vec();
    there.sort_unstable();
    asked.sort_unstable();
    if there != asked {
        return Err(refusal(
            "BAD_INPUT",
            "Name every view of this place once. Someone may have added or removed one: look again.",
        ));
    }
    sqlx::query!(
        "UPDATE lore_place_views v
         SET position = o.place::int - 1, updated_by = $3, updated_at = now()
         FROM unnest($2::uuid[]) WITH ORDINALITY AS o(id, place)
         WHERE v.id = o.id AND v.lore_entry_id = $1",
        lore_entry_id,
        ids,
        by
    )
    .execute(&mut *tx)
    .await
    .map_err(database)?;
    tx.commit().await.map_err(database)
}

/// A view's name taken by another view of the same place.
pub(crate) fn named_twice(e: sqlx::Error) -> async_graphql::Error {
    match &e {
        sqlx::Error::Database(d) if d.constraint() == Some("lore_place_views_name") => {
            refusal("BAD_INPUT", "This place already has a view of that name")
        }
        _ => database(e),
    }
}

/// Lets go of superseded pictures no job still waits on, then deletes the
/// objects nothing names. Part of the image generation sweep.
pub async fn sweep(state: &AppState) -> Result<u64, sqlx::Error> {
    let mut conn = crate::db::acquire(&state.pg).await?;
    sqlx::query!(
        "WITH gone AS (
           UPDATE picture_reference_versions v
           SET object_deleted_at = now(), updated_at = now()
           WHERE v.object_deleted_at IS NULL AND v.superseded_at IS NOT NULL
             AND NOT EXISTS (
               SELECT 1 FROM image_generation_references r
               JOIN image_generation_jobs j ON j.id = r.job_id
               WHERE r.version_id = v.id AND j.state IN ('waiting', 'running'))
           RETURNING v.object_key
         )
         INSERT INTO picture_reference_orphans (object_key)
         SELECT DISTINCT object_key FROM gone
         ON CONFLICT DO NOTHING"
    )
    .execute(&mut *conn)
    .await?;
    drop(conn);
    delete_orphans(state).await
}

/// Deletes the objects no version names any more. An object that could not
/// be deleted stays listed, and the next sweep tries it again.
async fn delete_orphans(state: &AppState) -> Result<u64, sqlx::Error> {
    let mut conn = crate::db::acquire(&state.pg).await?;
    // Another version may still have it: that one lists it again when it goes.
    sqlx::query!(
        "DELETE FROM picture_reference_orphans o
         WHERE EXISTS (SELECT 1 FROM picture_reference_versions v
                       WHERE v.object_key = o.object_key AND v.object_deleted_at IS NULL)"
    )
    .execute(&mut *conn)
    .await?;
    let keys = sqlx::query_scalar!(
        "SELECT object_key FROM picture_reference_orphans ORDER BY created_at LIMIT $1",
        SWEEP_BATCH
    )
    .fetch_all(&mut *conn)
    .await?;
    drop(conn);
    if keys.is_empty() {
        return Ok(0);
    }
    let cfg = RustFsConfig::resolve(state).await;
    let mut deleted = Vec::with_capacity(keys.len());
    for key in keys {
        match rustfs::delete_object(&cfg, &key).await {
            Ok(()) => deleted.push(key),
            Err(e) => tracing::warn!(error = %e, "picture reference: an object was not deleted"),
        }
    }
    let mut conn = crate::db::acquire(&state.pg).await?;
    sqlx::query!(
        "DELETE FROM picture_reference_orphans WHERE object_key = ANY($1)",
        &deleted
    )
    .execute(&mut *conn)
    .await?;
    Ok(deleted.len() as u64)
}
