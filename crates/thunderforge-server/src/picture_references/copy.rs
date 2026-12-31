//! Approved pictures go with a copy of their character or entry (FR-033).
//!
//! A character moved to its player's own world always keeps its sheet. Every
//! other copy carries references only for someone who could change the
//! original, and otherwise says nothing of them: a share code must not tell
//! anyone that a hidden character has a sheet. An administrator's standing is
//! not asked about, so a copy never carries more than the copier's own rights
//! would.
//!
//! A copy is a new version naming the same stored object. The original's row
//! is held until the copy commits, so its object cannot go in between.

use sqlx::PgConnection;
use uuid::Uuid;

use super::{Caller, ENTITY_TYPE, PLACE_KIND, may_change_sheet, may_change_views};
use crate::moderation::{effective_status_pg, reach::record_adoption};

/// Whose copy it is and where it goes.
#[derive(Debug, Clone, Copy)]
pub struct Copying {
    pub by: Uuid,
    pub destination_world_id: Uuid,
    /// A character going to its player's own world.
    pub rescue: bool,
}

fn refused(e: async_graphql::Error) -> sqlx::Error {
    sqlx::Error::Protocol(e.message)
}

/// Gives the copied character `to` the sheet of `from`.
pub async fn sheet(
    conn: &mut PgConnection,
    copying: Copying,
    from: Uuid,
    to: Uuid,
) -> Result<(), sqlx::Error> {
    if !copying.rescue
        && may_change_sheet(conn, Caller::person(copying.by, false), from)
            .await
            .map_err(refused)?
            .is_err()
    {
        return Ok(());
    }
    let Some(sheet) = sqlx::query!(
        "SELECT subject, depicted_as, depicted_words, current_version_id
         FROM actor_reference_sheets WHERE actor_id = $1",
        from
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(());
    };
    sqlx::query!(
        "INSERT INTO actor_reference_sheets
             (actor_id, subject, depicted_as, depicted_words, created_by, updated_by)
         VALUES ($1, $2, $4, $5, $3, $3)",
        to,
        sheet.subject,
        copying.by,
        sheet.depicted_as,
        sheet.depicted_words
    )
    .execute(&mut *conn)
    .await?;
    let copied = version(conn, copying, sheet.current_version_id, Some(to), None).await?;
    sqlx::query!(
        "UPDATE actor_reference_sheets SET current_version_id = $2 WHERE actor_id = $1",
        to,
        copied
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Gives the copied entry `to` the views of `from`, in their order. Views
/// show only on a location, so the copy of a location stays one.
pub async fn views(
    conn: &mut PgConnection,
    copying: Copying,
    from: Uuid,
    to: Uuid,
) -> Result<(), sqlx::Error> {
    if !copying.rescue
        && !may_change_views(conn, Caller::person(copying.by, false), from)
            .await
            .map_err(refused)?
    {
        return Ok(());
    }
    let views = sqlx::query!(
        "SELECT name, words, position, current_version_id FROM lore_place_views
         WHERE lore_entry_id = $1 ORDER BY position",
        from
    )
    .fetch_all(&mut *conn)
    .await?;
    if views.is_empty() {
        return Ok(());
    }
    for view in views {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO lore_place_views
                 (id, lore_entry_id, name, words, position, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $6)",
            id,
            to,
            view.name,
            view.words,
            view.position,
            copying.by
        )
        .execute(&mut *conn)
        .await?;
        let copied = version(conn, copying, view.current_version_id, None, Some(id)).await?;
        sqlx::query!(
            "UPDATE lore_place_views SET current_version_id = $2 WHERE id = $1",
            id,
            copied
        )
        .execute(&mut *conn)
        .await?;
    }
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = $3
         WHERE id = $2 AND kind IS NULL
           AND EXISTS (SELECT 1 FROM world_lore_entries WHERE id = $1 AND kind = $3)",
        from,
        to,
        PLACE_KIND
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// The approved picture as the first version of its new owner. None when
/// there is no picture, or it is taken down.
async fn version(
    conn: &mut PgConnection,
    copying: Copying,
    from: Option<Uuid>,
    actor_id: Option<Uuid>,
    view_id: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let Some(from) = from else {
        return Ok(None);
    };
    if effective_status_pg(conn, ENTITY_TYPE, from)
        .await?
        .is_some()
    {
        return Ok(None);
    }
    let held = sqlx::query_scalar!(
        "SELECT id FROM picture_reference_versions
         WHERE id = $1 AND removed_at IS NULL AND object_deleted_at IS NULL FOR SHARE",
        from
    )
    .fetch_optional(&mut *conn)
    .await?;
    if held.is_none() {
        return Ok(None);
    }
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO picture_reference_versions
             (id, world_id, actor_id, view_id, version, object_key, width, height, byte_size,
              subject, words, created_by, updated_by)
         SELECT $1, $2, $3, $4, 1, object_key, width, height, byte_size, subject, words, $5, $5
         FROM picture_reference_versions WHERE id = $6",
        id,
        copying.destination_world_id,
        actor_id,
        view_id,
        copying.by,
        from
    )
    .execute(&mut *conn)
    .await?;
    record_adoption(
        conn,
        ENTITY_TYPE,
        from,
        id,
        copying.destination_world_id,
        copying.by,
    )
    .await?;
    Ok(Some(id))
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod copy_tests;
