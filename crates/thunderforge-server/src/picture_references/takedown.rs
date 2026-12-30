//! What an administrator answering a notice about an approved picture needs
//! besides the case: the pictures painted from it (FR-032). They are listed,
//! not taken down: each is for the administrator to judge.

use async_graphql::SimpleObject;
use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use super::ENTITY_TYPE;
use crate::image_generation::graphql::asset_urls;

/// A picture painted from a reference that a notice names.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct PictureMadeFromReference {
    pub world_id: Uuid,
    /// What the picture was made for: `actor`, `lore_entry`, `world`,
    /// `scene`, `actor_sheet` or `place_view`.
    pub target_kind: String,
    pub target_id: Uuid,
    pub asset_id: Uuid,
    pub url: String,
    pub created_at: DateTime<Utc>,
}

/// The kept pictures painted from the case's reference or from the copies its
/// takedown reached, newest first. Empty for a case about anything else.
pub async fn made_from(
    conn: &mut PgConnection,
    case_id: Uuid,
) -> Result<Vec<PictureMadeFromReference>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT DISTINCT j.id, j.world_id, j.target_kind, j.target_id,
                  j.asset_kind AS "asset_kind!", j.asset_id AS "asset_id!", j.created_at
           FROM content_moderation_actions a
           JOIN image_generation_references r ON r.version_id = a.entity_id
           JOIN image_generation_jobs j ON j.id = r.job_id
           WHERE a.entity_type = $2 AND (a.case_id = $1 OR a.parent_case_id = $1)
             AND j.state = 'accepted' AND j.asset_id IS NOT NULL
           ORDER BY j.created_at DESC, j.id"#,
        case_id,
        ENTITY_TYPE
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| PictureMadeFromReference {
            world_id: r.world_id,
            url: asset_urls(&r.asset_kind, r.asset_id).0,
            target_kind: r.target_kind,
            target_id: r.target_id,
            asset_id: r.asset_id,
            created_at: r.created_at,
        })
        .collect())
}

#[cfg(test)]
#[path = "takedown_tests.rs"]
mod takedown_tests;
