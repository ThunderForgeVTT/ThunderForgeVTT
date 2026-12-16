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

use chrono::NaiveDateTime;
use diesel::prelude::*;
use diesel::sql_types;
use serde_json::Value;
use uuid::Uuid;

use super::ActorImportKind;
use super::snapshot::ActorState;
use crate::schema::{actor_imports, brought_characters};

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
pub(crate) fn forget_sheets_of_sync(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> QueryResult<Forgotten> {
    let keys = super::storage::file_keys_of_sync(conn, user_id)?
        .into_iter()
        .map(|(_, _, key)| key)
        .collect();

    // Columns that reference the user with no ON DELETE action. A record
    // the account wrote in someone else's world stays, under that world's
    // owner, rather than holding the deletion back.
    for (table, column) in [
        ("actor_imports", "created_by"),
        ("actor_imports", "updated_by"),
        ("world_staged_content", "player_user_id"),
        ("world_staged_content", "created_by"),
        ("world_staged_content", "updated_by"),
        ("world_staged_content", "decided_by"),
    ] {
        diesel::sql_query(format!(
            "UPDATE {table} AS t SET {column} = w.created_by \
             FROM worlds AS w WHERE t.world_id = w.id AND t.{column} = $1"
        ))
        .bind::<sql_types::Uuid, _>(user_id)
        .execute(conn)?;
    }

    let characters = diesel::delete(
        brought_characters::table.filter(brought_characters::owner_user_id.eq(user_id)),
    )
    .execute(conn)? as i64;
    Ok(Forgotten { characters, keys })
}

/// [`forget_sheets_of_sync`] through sqlx (spec 109): the same writes in the
/// same order, inside the deletion's transaction.
///
/// The Diesel version builds its six hand-backs from a list of names; here
/// each is a checked statement of its own, in that list's order, so no name
/// is ever formatted into SQL.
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

type ImportRow = (
    Uuid,
    Uuid,
    Option<Uuid>,
    ActorImportKind,
    Option<Uuid>,
    Value,
    Value,
    Option<String>,
    NaiveDateTime,
);

/// Copies the import records of rescued actors onto their copies in
/// `destination`, oldest first so a rollback's `restored_from` is mapped
/// before it is needed. The version link is kept: a file the player brought
/// stays theirs, and one the departing account brought is cleared when that
/// account's versions are deleted.
///
/// The snapshot's links are pointed at the copied abilities and items; a
/// link to staged content is dropped, as the rescue drops the link itself.
pub(crate) fn keep_imports_of_rescued_sync(
    conn: &mut PgConnection,
    player: Uuid,
    destination: Uuid,
    actor_map: &HashMap<Uuid, Uuid>,
    ability_map: &HashMap<Uuid, Uuid>,
    item_map: &HashMap<Uuid, Uuid>,
) -> QueryResult<usize> {
    let sources: Vec<Uuid> = actor_map.keys().copied().collect();
    let rows: Vec<ImportRow> = actor_imports::table
        .filter(actor_imports::actor_id.eq_any(&sources))
        .order((actor_imports::applied_at.asc(), actor_imports::id.asc()))
        .select((
            actor_imports::id,
            actor_imports::actor_id,
            actor_imports::version_id,
            actor_imports::kind,
            actor_imports::restored_from,
            actor_imports::before_snapshot,
            actor_imports::written,
            actor_imports::plan_hash,
            actor_imports::applied_at,
        ))
        .load(conn)?;

    let mut ids: HashMap<Uuid, Uuid> = HashMap::new();
    for (id, actor, version, kind, restored_from, before, written, hash, applied_at) in rows {
        let Some(copy) = actor_map.get(&actor) else {
            continue;
        };
        let new_id = Uuid::new_v4();
        ids.insert(id, new_id);
        diesel::insert_into(actor_imports::table)
            .values((
                actor_imports::id.eq(new_id),
                actor_imports::world_id.eq(destination),
                actor_imports::actor_id.eq(*copy),
                actor_imports::version_id.eq(version),
                actor_imports::kind.eq(kind),
                actor_imports::restored_from.eq(restored_from.and_then(|r| ids.get(&r).copied())),
                actor_imports::before_snapshot.eq(remap_snapshot(before, ability_map, item_map)),
                actor_imports::written.eq(written),
                actor_imports::plan_hash.eq(hash),
                actor_imports::applied_at.eq(applied_at),
                actor_imports::created_by.eq(player),
                actor_imports::updated_by.eq(player),
            ))
            .execute(conn)?;
    }
    Ok(ids.len())
}

/// [`keep_imports_of_rescued_sync`] through sqlx (spec 109): the same rows,
/// oldest first, on the rescue's connection.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        insert_test_actor, insert_test_scene, insert_test_user, insert_test_world, test_app_state,
    };

    /// An account with one brought character in two versions, and an import
    /// it wrote onto a character in somebody else's world. Returns the
    /// account, that world's owner and the import's id.
    fn an_account_with_sheets(conn: &mut PgConnection) -> (Uuid, Uuid, Uuid) {
        use crate::schema::sheet_import_versions;

        let user = insert_test_user(conn);
        let owner = insert_test_user(conn);
        let world = insert_test_world(conn, owner);
        let scene = insert_test_scene(conn, world, owner);
        let actor = insert_test_actor(conn, world, scene, owner);

        let character = Uuid::now_v7();
        diesel::insert_into(brought_characters::table)
            .values((
                brought_characters::id.eq(character),
                brought_characters::owner_user_id.eq(user),
                brought_characters::system_id.eq("dnd5e"),
                brought_characters::name.eq("Aria"),
                brought_characters::created_by.eq(user),
                brought_characters::updated_by.eq(user),
            ))
            .execute(conn)
            .expect("character");
        for version in [1, 2] {
            diesel::insert_into(sheet_import_versions::table)
                .values((
                    sheet_import_versions::character_id.eq(character),
                    sheet_import_versions::version_no.eq(version),
                    sheet_import_versions::file_key
                        .eq(super::super::storage::object_key(user, character, version)),
                    sheet_import_versions::file_sha256.eq("0".repeat(64)),
                    sheet_import_versions::file_bytes.eq(1),
                    sheet_import_versions::file_pages.eq(1_i16),
                    sheet_import_versions::reader_id.eq("test"),
                    sheet_import_versions::reader_version.eq("1"),
                    sheet_import_versions::reading.eq(serde_json::json!({})),
                    sheet_import_versions::created_by.eq(user),
                    sheet_import_versions::updated_by.eq(user),
                ))
                .execute(conn)
                .expect("version");
        }
        let import = Uuid::now_v7();
        diesel::insert_into(actor_imports::table)
            .values((
                actor_imports::id.eq(import),
                actor_imports::world_id.eq(world),
                actor_imports::actor_id.eq(actor),
                actor_imports::kind.eq(ActorImportKind::Import),
                actor_imports::before_snapshot.eq(serde_json::json!({})),
                actor_imports::written.eq(serde_json::json!({})),
                actor_imports::applied_at.eq(chrono::Utc::now().naive_utc()),
                actor_imports::created_by.eq(user),
                actor_imports::updated_by.eq(user),
            ))
            .execute(conn)
            .expect("import");
        (user, owner, import)
    }

    /// What forgetting left: the count, the keys with the account's id taken
    /// out, and who the import now names as its writer and editor.
    fn outcome(
        conn: &mut PgConnection,
        forgotten: &Forgotten,
        user: Uuid,
        owner: Uuid,
        import: Uuid,
    ) -> (i64, Vec<String>, bool, i64) {
        let keys = forgotten
            .keys
            .iter()
            .map(|k| {
                // The ids differ between runs; the version file is the shape.
                assert!(k.starts_with(&format!("sheets/{user}/")));
                k.rsplit('/').next().unwrap_or_default().to_string()
            })
            .collect();
        let (created_by, updated_by): (Uuid, Uuid) = actor_imports::table
            .find(import)
            .select((actor_imports::created_by, actor_imports::updated_by))
            .first(conn)
            .expect("import");
        let left: i64 = brought_characters::table
            .filter(brought_characters::owner_user_id.eq(user))
            .count()
            .get_result(conn)
            .expect("count");
        (
            forgotten.characters,
            keys,
            created_by == owner && updated_by == owner,
            left,
        )
    }

    /// Spec 109 T019: the sqlx twin deletes, hands back and reports what
    /// `forget_sheets_of_sync` does.
    #[tokio::test]
    async fn the_sqlx_forget_does_what_the_diesel_one_does() {
        let state = test_app_state();
        let mut conn = state.db_pool.get().expect("connection");

        let (user, owner, import) = an_account_with_sheets(&mut conn);
        let forgotten = conn
            .transaction(|c| forget_sheets_of_sync(c, user))
            .expect("diesel");
        let by_diesel = outcome(&mut conn, &forgotten, user, owner, import);

        let (user, owner, import) = an_account_with_sheets(&mut conn);
        let forgotten = {
            use sqlx::Connection as _;
            let mut pg = crate::db::acquire(&state.pg).await.expect("pg");
            let mut tx = pg.begin().await.expect("begin");
            let forgotten = forget_sheets_of(&mut tx, user).await.expect("sqlx");
            tx.commit().await.expect("commit");
            forgotten
        };
        let by_sqlx = outcome(&mut conn, &forgotten, user, owner, import);

        assert_eq!(
            by_diesel,
            (1, vec!["1.pdf".to_string(), "2.pdf".to_string()], true, 0)
        );
        assert_eq!(by_sqlx, by_diesel);
    }
}
