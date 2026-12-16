//! Spec 082: who may write a shape.
//!
//! One answer for `createShape`, `updateShape`, `deleteShape` and
//! `clearShapes` (FR-006). A Game Master writes any shape in their world; a
//! player writes only the shapes they created, and only while they hold the
//! Shapes tool. Anyone else writes nothing.
//!
//! On a connection the caller holds, like `is_dm_of_scene_pg` beside it:
//! every shape mutation asks while holding one.

use uuid::Uuid;

use crate::auth::authoring_tools::effective_tools_on_pg;
use crate::auth::world_membership::is_dm_of_scene_pg;

/// What the caller may do to a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeAuthority {
    /// Runs the world: any shape, and its visibility.
    Dm,
    /// The shape is (or will be) theirs. It is always visible to players.
    Creator,
    /// Nothing. The caller is told the shape was not found.
    None,
}

/// What `user_id` may do to a shape on `scene_id` whose creator is
/// `created_by`, or to a new one when `created_by` is `None`.
pub async fn shape_authority_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
    created_by: Option<Uuid>,
) -> Result<ShapeAuthority, sqlx::Error> {
    if is_dm_of_scene_pg(conn, user_id, is_admin, scene_id).await? {
        return Ok(ShapeAuthority::Dm);
    }
    let Some(world_id) = sqlx::query_scalar!(
        "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(ShapeAuthority::None);
    };
    let holds_shapes = effective_tools_on_pg(conn, user_id, is_admin, world_id)
        .await?
        .iter()
        .any(|tool| tool == "shapes");
    let theirs = created_by.is_none_or(|creator| creator == user_id);
    Ok(if holds_shapes && theirs {
        ShapeAuthority::Creator
    } else {
        ShapeAuthority::None
    })
}

#[cfg(test)]
#[path = "shape_authority_tests.rs"]
mod tests;
