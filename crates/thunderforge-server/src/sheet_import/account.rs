//! What an account's end does to the sheets it brought (spec 048 T085).
//!
//! The files follow the account that uploaded them (the plan's open item 1):
//! they are deleted with it. The rows go inside the deletion's transaction,
//! and the objects after it commits, so a deletion that rolled back never
//! loses a file.
//!
//! A character rescued out of a deleted world (`collections::rescue`) keeps
//! the record of what was imported onto it. Where the file was the departing
//! account's, the record stays and its version link is cleared by the
//! foreign key, which the history shows as "file no longer kept".

use std::collections::HashMap;

use serde_json::Value;
use uuid::Uuid;

use super::ActorImportKind;
use super::snapshot::ActorState;

/// What deleting an account's sheets left to do after commit.
#[derive(Debug, Default)]
pub struct Forgotten {
    /// Brought characters deleted, with their versions.
    pub characters: i64,
    /// The stored files to delete once the transaction commits.
    pub keys: Vec<String>,
}

/// Deletes `user_id`'s brought characters (their versions cascade) and hands
/// what they wrote in worlds that remain to each world's owner, the way
/// `shape_cleanup` hands back an edited shape. Run inside the deletion's
/// transaction, after the account's own worlds go.
///
/// Each hand-back is a checked statement of its own, so no name is ever
/// formatted into SQL.
pub async fn forget_sheets_of(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<Forgotten, sqlx::Error> {
    let keys = super::storage::file_keys_of(&mut *conn, user_id)
        .await?
        .into_iter()
        .map(|(_, _, key)| key)
        .collect();

    // Columns that reference the user with no ON DELETE action. A record
    // the account wrote in someone else's world stays, under that world's
    // owner, rather than holding the deletion back.
    sqlx::query!(
        "UPDATE actor_imports AS t SET created_by = w.created_by
         FROM worlds AS w WHERE t.world_id = w.id AND t.created_by = $1",
        user_id,
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE actor_imports AS t SET updated_by = w.created_by
         FROM worlds AS w WHERE t.world_id = w.id AND t.updated_by = $1",
        user_id,
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE world_staged_content AS t SET player_user_id = w.created_by
         FROM worlds AS w WHERE t.world_id = w.id AND t.player_user_id = $1",
        user_id,
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE world_staged_content AS t SET created_by = w.created_by
         FROM worlds AS w WHERE t.world_id = w.id AND t.created_by = $1",
        user_id,
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE world_staged_content AS t SET updated_by = w.created_by
         FROM worlds AS w WHERE t.world_id = w.id AND t.updated_by = $1",
        user_id,
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE world_staged_content AS t SET decided_by = w.created_by
         FROM worlds AS w WHERE t.world_id = w.id AND t.decided_by = $1",
        user_id,
    )
    .execute(&mut *conn)
    .await?;

    let characters = sqlx::query!(
        "DELETE FROM brought_characters WHERE owner_user_id = $1",
        user_id,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected() as i64;
    Ok(Forgotten { characters, keys })
}

/// Deletes the stored files of an account whose deletion has committed.
/// Best effort, as `feedback::schedule` purges: a file that will not delete
/// is logged by key prefix and left, never a reason the deletion failed.
pub async fn delete_sheet_files(state: &crate::AppState, keys: &[String]) {
    if keys.is_empty() {
        return;
    }
    let cfg = crate::storage::rustfs::RustFsConfig::resolve(state).await;
    for key in keys {
        if let Err(error) = crate::storage::rustfs::delete_object(&cfg, key).await {
            tracing::warn!(%error, "a deleted account's sheet file was not deleted");
        }
    }
}

/// Copies the import records of rescued actors onto their copies in
/// `destination`, oldest first so a rollback's `restored_from` is mapped
/// before it is needed. The version link is kept: a file the player brought
/// stays theirs, and one the departing account brought is cleared when that
/// account's versions are deleted.
///
/// The snapshot's links are pointed at the copied abilities and items; a
/// link to staged content is dropped, as the rescue drops the link itself.
///
/// On the rescue's connection.
pub(crate) async fn keep_imports_of_rescued(
    conn: &mut sqlx::PgConnection,
    player: Uuid,
    destination: Uuid,
    actor_map: &HashMap<Uuid, Uuid>,
    ability_map: &HashMap<Uuid, Uuid>,
    item_map: &HashMap<Uuid, Uuid>,
) -> Result<usize, sqlx::Error> {
    let sources: Vec<Uuid> = actor_map.keys().copied().collect();
    let rows = sqlx::query!(
        r#"SELECT id, actor_id, version_id, kind AS "kind: ActorImportKind", restored_from,
                  before_snapshot, written, plan_hash, applied_at
           FROM actor_imports
           WHERE actor_id = ANY($1)
           ORDER BY applied_at ASC, id ASC"#,
        &sources[..],
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut ids: HashMap<Uuid, Uuid> = HashMap::new();
    for row in rows {
        let Some(copy) = actor_map.get(&row.actor_id) else {
            continue;
        };
        let new_id = Uuid::new_v4();
        ids.insert(row.id, new_id);
        sqlx::query!(
            "INSERT INTO actor_imports (id, world_id, actor_id, version_id, kind, restored_from,
                 before_snapshot, written, plan_hash, applied_at, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11)",
            new_id,
            destination,
            *copy,
            row.version_id,
            row.kind as ActorImportKind,
            row.restored_from.and_then(|r| ids.get(&r).copied()),
            remap_snapshot(row.before_snapshot, ability_map, item_map),
            row.written,
            row.plan_hash,
            row.applied_at,
            player,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(ids.len())
}

/// The snapshot with its links pointed at the copies. A snapshot that does
/// not parse is kept as it was: rolling back drops a link it cannot find.
fn remap_snapshot(
    before: Value,
    ability_map: &HashMap<Uuid, Uuid>,
    item_map: &HashMap<Uuid, Uuid>,
) -> Value {
    let Ok(mut state) = serde_json::from_value::<ActorState>(before.clone()) else {
        return before;
    };
    state.abilities.retain(|link| link.staged_id.is_none());
    for link in &mut state.abilities {
        link.ability_id = link.ability_id.and_then(|a| ability_map.get(&a).copied());
    }
    state.inventory.retain(|link| link.staged_id.is_none());
    for link in &mut state.inventory {
        link.item_id = link.item_id.and_then(|i| item_map.get(&i).copied());
    }
    serde_json::to_value(state).unwrap_or(before)
}
