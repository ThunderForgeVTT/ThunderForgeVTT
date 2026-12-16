//! `shapeCreators(sceneId)` — who drew on a scene, for the Game Master's
//! "clear a player's shapes" picker (spec 082 US4, research R6).

use async_graphql::{Context, Error, Object, Result as GraphQLResult, SimpleObject};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::shape_authority::ShapeAuthority;
use crate::graphql::{app_state, authenticated_user};
use crate::world::twins::shape_authority;

/// One person who drew on a scene and does not run its world.
#[derive(SimpleObject, Debug, Clone, PartialEq)]
pub struct ShapeCreator {
    pub user_id: Uuid,
    /// `users.username`, as the grants card shows it.
    pub display_name: String,
    /// False once they left or were removed from the world.
    pub is_member: bool,
    /// Their shapes on this scene, every level.
    pub shape_count: i32,
}

#[derive(Default)]
pub struct ShapeCreatorsQuery;

#[Object]
impl ShapeCreatorsQuery {
    /// Each creator of a shape on the scene who is not an Owner or GM of its
    /// world today, by display name. A Game Master of the scene only; anyone
    /// else is told the scene was not found.
    async fn shape_creators(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
    ) -> GraphQLResult<Vec<ShapeCreator>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        async {
            if shape_authority(&mut conn, user_id, is_admin, scene_id, None).await?
                != ShapeAuthority::Dm
            {
                return Err(sqlx::Error::RowNotFound);
            }
            creators_on(&mut conn, scene_id).await
        }
        .await
        .map_err(|e| match crate::db::Failure::of(&e) {
            crate::db::Failure::NotFound => Error::new("Scene not found"),
            _ => Error::new("Failed to list shape creators"),
        })
    }
}

async fn creators_on(
    conn: &mut PgConnection,
    scene_id: Uuid,
) -> Result<Vec<ShapeCreator>, sqlx::Error> {
    let world_id = sqlx::query_scalar!("SELECT world_id FROM scenes WHERE scene_id = $1", scene_id)
        .fetch_one(&mut *conn)
        .await?;
    // `create_world` writes no member row for its creator, who is the
    // world's Owner all the same (`auth::world_membership`).
    let creator = sqlx::query_scalar!("SELECT created_by FROM worlds WHERE id = $1", world_id)
        .fetch_one(&mut *conn)
        .await?;
    let per_creator: Vec<(Uuid, i64)> = sqlx::query!(
        r#"SELECT created_by, count(*) AS "count!" FROM shapes
           WHERE scene_id = $1 GROUP BY created_by"#,
        scene_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.created_by, row.count))
    .collect();
    let creator_ids: Vec<Uuid> = per_creator.iter().map(|c| c.0).collect();
    let names: Vec<(Uuid, String)> = sqlx::query!(
        "SELECT id, username FROM users WHERE id = ANY($1) ORDER BY username",
        &creator_ids
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.id, row.username))
    .collect();
    let counts = names.into_iter().filter_map(|(user_id, name)| {
        let count = per_creator.iter().find(|c| c.0 == user_id)?.1;
        Some((user_id, name, count))
    });
    let roles: Vec<(Uuid, String)> = sqlx::query!(
        "SELECT user_id, role FROM world_members WHERE world_id = $1 AND user_id = ANY($2)",
        world_id,
        &creator_ids
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.user_id, row.role))
    .collect();

    Ok(counts
        .filter_map(|(user_id, display_name, count)| {
            let role = roles.iter().find(|r| r.0 == user_id).map(|r| r.1.as_str());
            // Whoever runs the world today is not a "player's shapes" entry.
            if user_id == creator || matches!(role, Some("Owner" | "GM")) {
                return None;
            }
            Some(ShapeCreator {
                user_id,
                display_name,
                is_member: role.is_some(),
                shape_count: count as i32,
            })
        })
        .collect())
}

#[cfg(test)]
#[path = "shape_creators_tests.rs"]
mod tests;
