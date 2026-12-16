//! The links an actor holds to staged pieces, for the sheet to mark
//! "awaiting the GM" (spec 048 FR-034). The play reads withhold these links;
//! this read is only for showing them.

use uuid::Uuid;

use super::error::SheetImportError;
use super::records::require_sees_actor;
use crate::staged_content::StagedState;
use crate::state::AppState;

/// One link to a piece the world does not hold yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedLink {
    /// The link row: an actor ability or an inventory entry.
    pub id: Uuid,
    pub staged_id: Uuid,
    /// A vocabulary type, or `item`.
    pub kind: String,
    pub name: String,
    pub state: StagedState,
}

/// Every staged link on the actor, by name.
pub async fn staged_links_for(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
) -> Result<Vec<StagedLink>, sqlx::Error> {
    let mut links = sqlx::query_as!(
        StagedLink,
        r#"SELECT a.id, s.id AS staged_id, s.kind, s.name, s.state AS "state: StagedState"
           FROM world_actor_abilities AS a
           INNER JOIN world_staged_content AS s ON s.id = a.staged_id
           WHERE a.actor_id = $1"#,
        actor_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    links.extend(
        sqlx::query_as!(
            StagedLink,
            r#"SELECT i.id, s.id AS staged_id, s.kind, s.name, s.state AS "state: StagedState"
               FROM world_actor_inventory AS i
               INNER JOIN world_staged_content AS s ON s.id = i.staged_id
               WHERE i.actor_id = $1"#,
            actor_id,
        )
        .fetch_all(&mut *conn)
        .await?,
    );
    links.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    Ok(links)
}

/// `actorStagedLinks`: anyone who may see the actor, as the sheet is.
pub async fn actor_staged_links_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> Result<Vec<StagedLink>, SheetImportError> {
    require_sees_actor(state, user_id, is_admin, actor_id).await?;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|e| SheetImportError::Database(e.to_string()))?;
    Ok(staged_links_for(&mut conn, actor_id).await?)
}
