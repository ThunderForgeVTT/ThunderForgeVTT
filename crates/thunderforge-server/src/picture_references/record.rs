//! What a picture was painted from, for its record (FR-030), and whether
//! using it would show players something they cannot see (FR-023).

use async_graphql::{Error, Result as GraphQLResult, SimpleObject};
use sqlx::PgConnection;
use uuid::Uuid;

use super::uses::Kind;
use super::{Caller, ENTITY_TYPE, database, may_change_sheet, may_change_views, refusal};
use crate::image_generation::admission::Requester;

/// One reference a picture was painted from. Everyone who may read the
/// record learns that it was used; only someone who may change the character
/// or place learns which one it shows.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct UsedPictureReference {
    /// The "image N" the generator was told about, from 1.
    pub position: i32,
    /// Null unless you may change the character or place it shows.
    pub kind: Option<Kind>,
    /// Which version of the picture. Null for a portrait, and unless you
    /// may change what it shows.
    pub version: Option<i32>,
    /// The picture used is gone (a replaced one is not). Only ever true for
    /// whoever may change what it shows.
    pub removed: bool,
    /// The character's or view's name. Null unless you may change it.
    pub name: Option<String>,
    /// The character (`SHEET`, `PORTRAIT`) or view (`VIEW`), to paint from
    /// it again. Null unless you may change it.
    pub id: Option<Uuid>,
}

/// [`of_job`] for whoever is asking, through whatever they ask with.
pub async fn of_job_for(
    conn: &mut PgConnection,
    who: &Requester,
    job_id: Uuid,
) -> GraphQLResult<Vec<UsedPictureReference>> {
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM image_generation_jobs WHERE id = $1",
        job_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?;
    let Some(world_id) = world_id else {
        return Ok(Vec::new());
    };
    let caller = super::ask::caller(conn, who, world_id).await?;
    of_job(conn, caller, job_id).await
}

/// A job's references in their order, as `who` may read them.
pub async fn of_job(
    conn: &mut PgConnection,
    who: Caller,
    job_id: Uuid,
) -> GraphQLResult<Vec<UsedPictureReference>> {
    let rows = sqlx::query!(
        r#"SELECT r.position, r.kind, r.version, j.target_id,
                  v.actor_id AS "actor_id?", a.label AS "label?",
                  p.id AS "view_id?", p.lore_entry_id AS "lore_entry_id?",
                  p.name AS "view_name?", t.label AS "target_label?",
                  CASE WHEN r.kind = 'portrait' THEN
                      NOT EXISTS (SELECT 1 FROM world_actor_images i
                                  WHERE i.actor_id = j.target_id AND i.role = 'portrait'
                                    AND i.asset_id = r.portrait_asset_id)
                  ELSE v.id IS NULL OR v.removed_at IS NOT NULL
                  END AS "removed!",
                  r.version_id
           FROM image_generation_references r
           JOIN image_generation_jobs j ON j.id = r.job_id
           LEFT JOIN picture_reference_versions v ON v.id = r.version_id
           LEFT JOIN world_actors a ON a.id = v.actor_id
           LEFT JOIN lore_place_views p ON p.id = v.view_id
           LEFT JOIN world_actors t ON r.kind = 'portrait' AND t.id = j.target_id
           WHERE r.job_id = $1
           ORDER BY r.position"#,
        job_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let mut used = Vec::with_capacity(rows.len());
    for row in rows {
        let kind = Kind::parse(&row.kind).ok_or_else(|| Error::new("Unknown reference"))?;
        // Whose picture it is, when that still exists.
        let shown = match kind {
            Kind::Sheet => row.actor_id.zip(row.label),
            Kind::View => row.view_id.zip(row.view_name),
            Kind::Portrait => row.target_label.map(|label| (row.target_id, label)),
        };
        let shown = match (shown, row.lore_entry_id) {
            (Some(shown), Some(entry_id)) => may_change_views(conn, who, entry_id)
                .await?
                .then_some(shown),
            (Some(shown), None) => may_change_sheet(conn, who, shown.0)
                .await?
                .is_ok()
                .then_some(shown),
            (None, _) => None,
        };
        // Anyone else learns that one was used, and nothing of it (FR-030).
        let Some((id, name)) = shown else {
            used.push(UsedPictureReference {
                position: row.position.into(),
                kind: None,
                version: None,
                removed: false,
                name: None,
                id: None,
            });
            continue;
        };
        let down = match row.version_id {
            Some(id) if !row.removed => {
                crate::moderation::effective_status_pg(conn, ENTITY_TYPE, id)
                    .await
                    .map_err(database)?
                    .is_some()
            }
            _ => false,
        };
        used.push(UsedPictureReference {
            position: row.position.into(),
            kind: Some(kind),
            version: row.version,
            removed: row.removed || down,
            name: Some(name),
            id: Some(id),
        });
    }
    Ok(used)
}

/// Whether a job's picture shows a character or place that not every player
/// sees, somewhere a player would see it (FR-023, research R11). A sheet or
/// a view never does: only its editors see one. A world's and a scene's
/// pictures always may. Something shown to one character only counts as
/// hidden here, and as seen where the picture would go.
pub async fn hidden_onto_visible(conn: &mut PgConnection, job_id: Uuid) -> GraphQLResult<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
             SELECT 1 FROM image_generation_jobs j
             WHERE j.id = $1
               AND CASE j.target_kind
                   WHEN 'world' THEN true
                   WHEN 'scene' THEN true
                   WHEN 'actor' THEN EXISTS (
                       SELECT 1 FROM world_actors a WHERE a.id = j.target_id
                         AND (NOT a.is_npc OR a.visible_to_players
                              OR EXISTS (SELECT 1 FROM world_reveals w
                                         WHERE w.target_actor_id = a.id)))
                   WHEN 'lore_entry' THEN EXISTS (
                       SELECT 1 FROM world_lore_entries e WHERE e.id = j.target_id
                         AND (NOT e.hidden
                              OR EXISTS (SELECT 1 FROM world_reveals w
                                         WHERE w.target_lore_entry_id = e.id)))
                   ELSE false END
               AND EXISTS (
                   SELECT 1 FROM image_generation_references r
                   JOIN picture_reference_versions v ON v.id = r.version_id
                   LEFT JOIN world_actors a ON a.id = v.actor_id
                   LEFT JOIN lore_place_views p ON p.id = v.view_id
                   LEFT JOIN world_lore_entries e ON e.id = p.lore_entry_id
                   WHERE r.job_id = j.id
                     AND ((a.is_npc AND NOT a.visible_to_players
                           AND NOT EXISTS (SELECT 1 FROM world_reveals w
                                           WHERE w.target_actor_id = a.id
                                             AND w.to_actor_id IS NULL))
                       OR (e.hidden
                           AND NOT EXISTS (SELECT 1 FROM world_reveals w
                                           WHERE w.target_lore_entry_id = e.id
                                             AND w.to_actor_id IS NULL))))
           ) AS "hidden!""#,
        job_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(database)
}

/// Accepting such a picture without saying so.
pub fn hidden_refusal() -> Error {
    refusal(
        "HIDDEN_REFERENCES",
        "This picture was painted from a character or place that players can't see, and players would see it here. To use it anyway, accept it with confirmHidden: true.",
    )
}

/// A copied image keeps what its record says it was painted from. Copies
/// the references of every record just copied onto `new_target`.
pub async fn copy_to_records(
    conn: &mut PgConnection,
    asset_kind: &str,
    new_target: Uuid,
    copied_by: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO image_generation_references
             (job_id, position, kind, version_id, portrait_asset_id, version,
              created_by, updated_by)
         SELECT j.id, r.position, r.kind, r.version_id, r.portrait_asset_id, r.version, $3, $3
         FROM image_generation_jobs j
         JOIN image_generation_references r ON r.job_id = j.copied_from
         WHERE j.asset_kind = $1 AND j.target_id = $2
         ON CONFLICT DO NOTHING",
        asset_kind,
        new_target,
        copied_by
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}
