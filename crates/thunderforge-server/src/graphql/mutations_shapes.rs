//! GraphQL mutations for scene shapes (native canvas authoring: freehand
//! strokes, rectangles, ellipses, lines, and text drawn directly on the
//! canvas). Mirrors `mutations_walls.rs`'s scene-ownership and real-time
//! NOTIFY pattern.

use async_graphql::{Context, Error, Result as GraphQLResult};
use chrono::Utc;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::shape_authority::ShapeAuthority;
#[cfg(test)]
use crate::graphql::GraphQLShapeKind;
use crate::graphql::{
    GraphQLCreateShapeInput, GraphQLShape, GraphQLUpdateShapeInput, app_state, authenticated_user,
};
use crate::models::Shape;
use crate::play_pause::gate::{refusal_or_pg, refuse_scene_if_paused_pg};
use crate::world::twins::shape_authority;
use crate::world_events::{EVENT_CODE_SHAPE_CHANGED, record_world_event_pg, world_id_for_scene_pg};

/// Record a shape change, best-effort (`record_world_event_pg` logs failure).
async fn announce(
    conn: &mut PgConnection,
    action: &str,
    shape_id: Uuid,
    scene_id: Uuid,
    user_id: Uuid,
) {
    if let Ok(world_id) = world_id_for_scene_pg(conn, scene_id).await {
        let _ = record_world_event_pg(
            conn,
            world_id,
            EVENT_CODE_SHAPE_CHANGED,
            Some(serde_json::json!({
                "action": action,
                "shape_id": shape_id,
                "scene_id": scene_id,
            })),
            user_id,
        )
        .await;
    }
}

/// A shape's scene and creator, if the shape exists.
async fn scene_and_creator(
    conn: &mut PgConnection,
    shape_id: Uuid,
) -> Result<Option<(Uuid, Uuid)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT scene_id, created_by FROM shapes WHERE shape_id = $1 LIMIT 1",
        shape_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .map(|row| (row.scene_id, row.created_by)))
}

#[derive(Default)]
pub struct ShapeMutation;

#[async_graphql::Object]
impl ShapeMutation {
    /// Create a new shape on a scene: a Game Master, or a player holding the
    /// Shapes tool, whose shape is always visible to players (spec 082)
    async fn create_shape(
        &self,
        ctx: &Context<'_>,
        input: GraphQLCreateShapeInput,
    ) -> GraphQLResult<GraphQLShape> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let now = Utc::now().naive_utc();

        let shape_id = uuid::Uuid::now_v7();
        let scene_id = input.scene_id;
        let level_id = input.level_id;
        let kind = input.kind.as_db_str().to_string();
        let geometry = input.geometry.0;
        let text = input.text;
        let style = input.style.map(|j| j.0);
        let visible_to_players = input.visible_to_players.unwrap_or(false);
        let metadata = input.metadata.map(|j| j.0);

        let inserted_shape = async {
            let conn = &mut *conn;
            // 🔐 Spec 082: a Game Master draws anything; a player holding
            // the Shapes tool draws their own, always visible to players.
            // See `auth::shape_authority`.
            let visible_to_players =
                match shape_authority(conn, user_id, is_admin, scene_id, None).await? {
                    ShapeAuthority::Dm => visible_to_players,
                    ShapeAuthority::Creator => true,
                    ShapeAuthority::None => return Err(sqlx::Error::RowNotFound),
                };
            refuse_scene_if_paused_pg(conn, scene_id).await?;

            // A `NULL` level is left to the `fill_entry_level` trigger, which
            // puts the shape on the scene's entry level.
            let shape = sqlx::query_as!(
                Shape,
                "INSERT INTO shapes (shape_id, scene_id, level_id, kind, geometry, text, style,
                     visible_to_players, metadata, created_by, updated_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10, $11, $11)
                 RETURNING shape_id, scene_id, kind, geometry, text, style, visible_to_players, metadata,
                       created_by, updated_by, created_at, updated_at, level_id",
                shape_id,
                scene_id,
                level_id,
                kind,
                geometry,
                text,
                style,
                visible_to_players,
                metadata,
                user_id,
                now,
            )
            .fetch_one(&mut *conn)
            .await?;

            announce(conn, "created", shape_id, scene_id, user_id).await;

            Ok::<_, sqlx::Error>(shape)
        }
        .await
        .map_err(|e| {
            refusal_or_pg(
                e,
                "Failed to create shape (scene not found or not owned by you)",
            )
        })?;

        Ok(GraphQLShape::from(inserted_shape))
    }

    /// Update a shape: a Game Master any, a player only their own (spec 082)
    async fn update_shape(
        &self,
        ctx: &Context<'_>,
        shape_id: uuid::Uuid,
        input: GraphQLUpdateShapeInput,
    ) -> GraphQLResult<GraphQLShape> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let update_data = crate::models::ShapeUpdate {
            geometry: input.geometry.map(|j| j.0),
            text: input.text,
            style: input.style.map(|j| j.0),
            visible_to_players: input.visible_to_players,
            metadata: input.metadata.map(|j| j.0),
            updated_by: user_id,
        };

        let updated_shape = async {
            let conn = &mut *conn;
            let mut update_data = update_data;

            // 🔐 Spec 082: a Game Master edits any shape; a player edits only
            // their own, and cannot hide it. See `auth::shape_authority`.
            let Some((scene_id, created_by)) = scene_and_creator(conn, shape_id).await? else {
                return Err(sqlx::Error::RowNotFound);
            };
            match shape_authority(conn, user_id, is_admin, scene_id, Some(created_by)).await? {
                ShapeAuthority::Dm => {}
                ShapeAuthority::Creator => update_data.visible_to_players = None,
                ShapeAuthority::None => return Err(sqlx::Error::RowNotFound),
            }
            refuse_scene_if_paused_pg(conn, scene_id).await?;

            // A field left out keeps its value, as the Diesel changeset skipped `None`.
            let u = update_data;
            let shape = sqlx::query_as!(
                Shape,
                "UPDATE shapes SET
                     geometry = COALESCE($2, geometry),
                     text = COALESCE($3, text),
                     style = COALESCE($4, style),
                     visible_to_players = COALESCE($5, visible_to_players),
                     metadata = COALESCE($6, metadata),
                     updated_by = $7
                 WHERE shape_id = $1
                 RETURNING shape_id, scene_id, kind, geometry, text, style, visible_to_players, metadata,
                       created_by, updated_by, created_at, updated_at, level_id",
                shape_id,
                u.geometry,
                u.text,
                u.style,
                u.visible_to_players,
                u.metadata,
                u.updated_by,
            )
            .fetch_one(&mut *conn)
            .await?;

            announce(conn, "updated", shape_id, shape.scene_id, user_id).await;

            Ok::<_, sqlx::Error>(shape)
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to update shape (not found or not owned by you)"))?;

        Ok(GraphQLShape::from(updated_shape))
    }

    /// Delete a shape: a Game Master any, a player only their own (spec 082)
    async fn delete_shape(&self, ctx: &Context<'_>, shape_id: uuid::Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let deleted = async {
            let conn = &mut *conn;
            // Look up the scene before deleting so we still have it for the NOTIFY payload.
            let found = scene_and_creator(conn, shape_id).await?;
            let scene_id = found.map(|(scene_id, _)| scene_id);

            // 🔐 Spec 082: a Game Master deletes any shape; a player only
            // their own. See `auth::shape_authority`.
            let authorized = match found {
                Some((scene_id, created_by)) => !matches!(
                    shape_authority(conn, user_id, is_admin, scene_id, Some(created_by)).await?,
                    ShapeAuthority::None
                ),
                None => false,
            };
            if !authorized {
                // Nothing was deleted, which is what an unauthorized
                // caller has always been told — the refusal reads the
                // same as "no such shape" and leaks nothing either way.
                return Ok(0);
            }
            if let Some(scene_id) = scene_id {
                refuse_scene_if_paused_pg(conn, scene_id).await?;
            }

            let deleted_count = sqlx::query!("DELETE FROM shapes WHERE shape_id = $1", shape_id)
                .execute(&mut *conn)
                .await?
                .rows_affected();

            if deleted_count > 0
                && let Some(scene_id) = scene_id
            {
                announce(conn, "deleted", shape_id, scene_id, user_id).await;
            }

            Ok::<_, sqlx::Error>(deleted_count)
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to delete shape"))?;

        Ok(deleted > 0)
    }
}

#[cfg(test)]
#[path = "mutations_shapes_tests.rs"]
pub(crate) mod tests;
