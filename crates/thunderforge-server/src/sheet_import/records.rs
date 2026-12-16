//! An actor's imports and rollbacks as the history shows them
//! (contracts/graphql-sheet-import.md, `actorImports`).

use uuid::Uuid;

use super::ActorImport;
use super::error::SheetImportError;
use crate::auth::actor_permissions::require_actor_permission;
use crate::graphql::types::ActorPermissionLevel;
use crate::state::AppState;

/// Who applied an import, as the history names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone)]
pub struct ImportRecord {
    pub import: ActorImport,
    pub applied_by: Person,
    pub version_no: Option<i32>,
    /// Paths the importer corrected (FR-022).
    pub corrected: Vec<String>,
    /// The file may be downloaded by this viewer: the owner or the GM.
    pub file_available: bool,
}

/// Diesel's [`person_pg`], for `graphql::assistants` (area G) until it
/// converts.
pub(crate) fn person(conn: &mut diesel::PgConnection, id: Uuid) -> diesel::QueryResult<Person> {
    use crate::schema::users;
    use diesel::prelude::*;
    let (username, first, last) = users::table
        .find(id)
        .select((users::username, users::first_name, users::last_name))
        .first::<(String, Option<String>, Option<String>)>(conn)?;
    let full = [first, last]
        .into_iter()
        .flatten()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Ok(Person {
        id,
        display_name: if full.is_empty() {
            username.clone()
        } else {
            full
        },
        username,
    })
}

/// Who `id` is, as the history names them.
pub(crate) async fn person_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Person, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT username, first_name, last_name FROM users WHERE id = $1 LIMIT 1",
        id,
    )
    .fetch_one(&mut *conn)
    .await?;
    let full = [row.first_name, row.last_name]
        .into_iter()
        .flatten()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Ok(Person {
        id,
        display_name: if full.is_empty() {
            row.username.clone()
        } else {
            full
        },
        username: row.username,
    })
}

/// Every record on the actor, newest first, as `viewer` may see them.
pub async fn records_for(
    conn: &mut sqlx::PgConnection,
    viewer: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> Result<Vec<ImportRecord>, SheetImportError> {
    let rows = sqlx::query!(
        r#"SELECT i.id, i.world_id, i.actor_id, i.version_id,
                  i.kind AS "kind: super::ActorImportKind", i.restored_from,
                  i.before_snapshot, i.written, i.plan_hash, i.applied_at,
                  i.created_by, i.updated_by,
                  v.version_no AS "version_no?", c.owner_user_id AS "owner?"
           FROM actor_imports AS i
           LEFT JOIN sheet_import_versions AS v ON v.id = i.version_id
           LEFT JOIN brought_characters AS c ON c.id = v.character_id
           WHERE i.actor_id = $1
           ORDER BY i.applied_at DESC, i.id DESC"#,
        actor_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let Some(world_id) = rows.first().map(|row| row.world_id) else {
        return Ok(Vec::new());
    };
    let runs_the_world = crate::world::twins::actor_in_world(conn, viewer, is_admin, world_id)
        .await
        .runs_the_world();
    let mut records = Vec::with_capacity(rows.len());
    for row in rows {
        let import = ActorImport {
            id: row.id,
            world_id: row.world_id,
            actor_id: row.actor_id,
            version_id: row.version_id,
            kind: row.kind,
            restored_from: row.restored_from,
            before_snapshot: row.before_snapshot,
            written: row.written,
            plan_hash: row.plan_hash,
            applied_at: row.applied_at,
            created_by: row.created_by,
            updated_by: row.updated_by,
        };
        let (version_no, owner) = (row.version_no, row.owner);
        let corrected = import
            .written
            .get("corrected")
            .and_then(|v| v.as_array())
            .map(|paths| {
                paths
                    .iter()
                    .filter_map(|p| p.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let file_available = version_no.is_some() && (runs_the_world || owner == Some(viewer));
        records.push(ImportRecord {
            applied_by: person_pg(conn, import.created_by).await?,
            version_no,
            corrected,
            file_available,
            import,
        });
    }
    Ok(records)
}

/// One record, as `viewer` sees it.
pub async fn record(
    conn: &mut sqlx::PgConnection,
    viewer: Uuid,
    is_admin: bool,
    import: &ActorImport,
) -> Result<ImportRecord, SheetImportError> {
    records_for(conn, viewer, is_admin, import.actor_id)
        .await?
        .into_iter()
        .find(|record| record.import.id == import.id)
        .ok_or_else(|| SheetImportError::Database("the import record vanished".into()))
}

/// Viewer or above on the actor, the actor visible to them, and a seat at
/// its table. The permission ladder's floor is Viewer for anyone, so the
/// seat is checked here: a stranger reads nothing about a character.
pub async fn require_sees_actor(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> Result<(), SheetImportError> {
    require_actor_permission(
        state,
        user_id,
        is_admin,
        actor_id,
        ActorPermissionLevel::Viewer,
    )
    .await
    .map_err(SheetImportError::from_permission)?;
    crate::auth::npc_visibility::require_actor_visible(
        state,
        crate::auth::viewer::Viewer::caller(user_id, is_admin),
        actor_id,
    )
    .await
    .map_err(SheetImportError::from_permission)?;
    let mut conn = crate::db::acquire(&state.pg).await?;
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    let seated = crate::world::twins::actor_in_world(&mut conn, user_id, is_admin, world_id)
        .await
        .role
        .is_some()
        || is_admin;
    if seated {
        Ok(())
    } else {
        Err(SheetImportError::Forbidden(
            "You are not at this table.".into(),
        ))
    }
}

/// `actorImports`: anyone who may see the actor ([`require_sees_actor`]).
/// Not behind the flag, like downloads: switching imports off does not hide
/// what was imported.
pub async fn actor_imports_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> Result<Vec<ImportRecord>, SheetImportError> {
    require_sees_actor(state, user_id, is_admin, actor_id).await?;
    let mut conn = crate::db::acquire(&state.pg).await?;
    records_for(&mut conn, user_id, is_admin, actor_id).await
}
