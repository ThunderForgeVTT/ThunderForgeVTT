//! Spec 082 US3/US4: the Game Master clears a scene's drawings at once —
//! all of them, or only some players' (research R5).

use async_graphql::{Context, Error, Result as GraphQLResult};
use sqlx::Connection as _;
use uuid::Uuid;

use crate::auth::shape_authority::ShapeAuthority;
use crate::graphql::{app_state, authenticated_user};
use crate::play_pause::gate::{refusal_or_pg, refuse_scene_if_paused_pg};
use crate::world::twins::shape_authority;
use crate::world_events::{EVENT_CODE_SHAPE_CHANGED, record_world_event_pg, world_id_for_scene_pg};

#[derive(Default)]
pub struct ClearShapesMutation;

#[async_graphql::Object]
impl ClearShapesMutation {
    /// Delete a scene's shapes, on every level: every one when `createdBy`
    /// is left out, only those creators' when it is given (`[]` deletes
    /// nothing). A Game Master of the scene only; anyone else is told the
    /// scene was not found. Answers how many were deleted.
    async fn clear_shapes(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
        created_by: Option<Vec<Uuid>>,
    ) -> GraphQLResult<i32> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let cleared = async {
            let conn = &mut *conn;
            // 🔐 A player may delete their own shapes one at a time; clearing
            // is the Game Master's. See `auth::shape_authority`.
            if shape_authority(conn, user_id, is_admin, scene_id, None).await? != ShapeAuthority::Dm
            {
                return Err(sqlx::Error::RowNotFound);
            }
            refuse_scene_if_paused_pg(conn, scene_id).await?;
            if created_by.as_ref().is_some_and(Vec::is_empty) {
                return Ok(0);
            }
            let world_id = world_id_for_scene_pg(conn, scene_id)
                .await
                .map_err(|_| sqlx::Error::RowNotFound)?;

            let mut tx = conn.begin().await?;
            let deleted: Vec<Uuid> = match &created_by {
                Some(creators) => {
                    sqlx::query_scalar!(
                        "DELETE FROM shapes WHERE scene_id = $1 AND created_by = ANY($2)
                         RETURNING shape_id",
                        scene_id,
                        creators,
                    )
                    .fetch_all(&mut *tx)
                    .await?
                }
                None => {
                    sqlx::query_scalar!(
                        "DELETE FROM shapes WHERE scene_id = $1 RETURNING shape_id",
                        scene_id
                    )
                    .fetch_all(&mut *tx)
                    .await?
                }
            };
            // One event per shape, which every client already handles,
            // recorded with the delete so neither lands without the other.
            // A failed event rolls the delete back (dropping `tx`).
            for shape_id in &deleted {
                record_world_event_pg(
                    &mut tx,
                    world_id,
                    EVENT_CODE_SHAPE_CHANGED,
                    Some(serde_json::json!({
                        "action": "deleted",
                        "shape_id": shape_id,
                        "scene_id": scene_id,
                    })),
                    user_id,
                )
                .await
                .map_err(|e| sqlx::Error::Protocol(e.message))?;
            }
            tx.commit().await?;
            Ok::<_, sqlx::Error>(deleted.len())
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to clear shapes (scene not found)"))?;

        Ok(cleared as i32)
    }
}

#[cfg(test)]
#[path = "mutations_clear_shapes_tests.rs"]
mod tests;
