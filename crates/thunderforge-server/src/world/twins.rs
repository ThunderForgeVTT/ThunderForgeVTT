//! Spec 109 (T022): sqlx twins of other areas' helpers that Area B1 calls.
//!
//! Each function here is a copy, query for query, of a Diesel function in
//! another area's file (named in its doc). Area B1 runs its queries through
//! sqlx, and a check made inside one of its transactions has to run on the
//! same connection, so it cannot call the Diesel original. The owning area
//! adds its own twin when it converts; Phase 5 (T031) points these callers at
//! it and deletes this file.

use sqlx::PgConnection;
use thunderforge_authz::{Actor, Role};
use uuid::Uuid;

use crate::auth::authoring_tools::{AUTHORING_TOOLS, resolve_member_tools};
use crate::auth::level_visibility::{LevelBrief, readable, resolve};
use crate::auth::shape_authority::ShapeAuthority;
use crate::auth::world_membership::WorldMembershipError;
use crate::combat::controllers::TokenControl;
use crate::graphql::types::ActorPermissionLevel;

// ---------------------------------------------------------------------------
// auth::world_membership
// ---------------------------------------------------------------------------

/// `auth::world_membership::require_world_member`.
pub async fn require_world_member(
    conn: &mut PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> Result<String, WorldMembershipError> {
    let member_role = sqlx::query_scalar!(
        "SELECT role FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
        world_id,
        user_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| WorldMembershipError::Database(e.to_string()))?;

    if let Some(role) = member_role {
        return Ok(role);
    }

    let is_creator = sqlx::query_scalar!(
        "SELECT id FROM worlds WHERE id = $1 AND created_by = $2 LIMIT 1",
        world_id,
        user_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| WorldMembershipError::Database(e.to_string()))?
    .is_some();

    if is_creator {
        Ok("Owner".to_string())
    } else {
        Err(WorldMembershipError::NotAMember)
    }
}

/// `auth::world_membership::actor_in_world`.
pub async fn actor_in_world(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> Actor {
    if is_admin {
        return Actor::site_admin();
    }
    match require_world_member(conn, user_id, world_id).await {
        Ok(stored) => Actor {
            role: Role::from_stored(&stored),
            is_site_admin: false,
        },
        Err(_) => Actor::stranger(),
    }
}

/// `auth::world_membership::is_dm_of_scene`.
pub async fn is_dm_of_scene(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let world_id = world_of_scene(conn, scene_id).await?;
    let Some(world_id) = world_id else {
        return Ok(false);
    };
    if is_admin {
        return Ok(true);
    }
    Ok(actor_in_world(conn, user_id, is_admin, world_id)
        .await
        .runs_the_world())
}

/// The world a scene belongs to, if the scene exists.
pub async fn world_of_scene(
    conn: &mut PgConnection,
    scene_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_optional(&mut *conn)
    .await
}

// ---------------------------------------------------------------------------
// auth::authoring_tools and auth::shape_authority
// ---------------------------------------------------------------------------

/// `auth::authoring_tools::effective_tools_on`.
pub async fn effective_tools_on(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    if actor_in_world(conn, user_id, is_admin, world_id)
        .await
        .runs_the_world()
    {
        return Ok(AUTHORING_TOOLS.iter().map(|id| (*id).to_string()).collect());
    }
    let Some(member_id) = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
        world_id,
        user_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Vec::new());
    };
    let granted = sqlx::query_scalar!(
        "SELECT tool FROM world_authoring_tool_grants WHERE world_member_id = $1",
        member_id
    )
    .fetch_all(&mut *conn)
    .await?;
    let revoked = sqlx::query_scalar!(
        "SELECT tool FROM world_authoring_tool_revocations WHERE world_member_id = $1",
        member_id
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(resolve_member_tools(&granted, &revoked))
}

/// `auth::shape_authority::shape_authority`.
pub async fn shape_authority(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
    created_by: Option<Uuid>,
) -> Result<ShapeAuthority, sqlx::Error> {
    if is_dm_of_scene(conn, user_id, is_admin, scene_id).await? {
        return Ok(ShapeAuthority::Dm);
    }
    let Some(world_id) = world_of_scene(conn, scene_id).await? else {
        return Ok(ShapeAuthority::None);
    };
    let holds_shapes = effective_tools_on(conn, user_id, is_admin, world_id)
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

// ---------------------------------------------------------------------------
// combat::controllers
// ---------------------------------------------------------------------------

/// `combat::controllers::token_control`.
pub async fn token_control(
    conn: &mut PgConnection,
    token_id: Uuid,
) -> Result<Option<TokenControl>, sqlx::Error> {
    sqlx::query_as!(
        TokenControl,
        "SELECT t.token_id, s.world_id, t.owner_user_id, t.actor_id
         FROM tokens t JOIN scenes s ON s.scene_id = t.scene_id
         WHERE t.token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_optional(&mut *conn)
    .await
}

async fn runs_the_world(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> bool {
    actor_in_world(conn, user_id, is_admin, world_id)
        .await
        .runs_the_world()
}

fn is_owner_level(level: &str) -> bool {
    ActorPermissionLevel::from_db_str(level)
        .is_some_and(|level| level.rank() >= ActorPermissionLevel::Owner.rank())
}

/// `combat::controllers::may_move`.
pub async fn may_move(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    token: &TokenControl,
) -> Result<bool, sqlx::Error> {
    if token.owner_user_id == Some(user_id) {
        return Ok(true);
    }
    let Some(actor_id) = token.actor_id else {
        return Ok(false);
    };
    let Some(actor_world) = sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(false);
    };
    if runs_the_world(conn, user_id, is_admin, actor_world).await {
        return Ok(true);
    }
    let level = sqlx::query_scalar!(
        "SELECT level FROM world_actor_permissions
         WHERE actor_id = $1 AND user_id = $2 LIMIT 1",
        actor_id,
        user_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(level.as_deref().is_some_and(is_owner_level))
}

/// `combat::controllers::controlled_tokens_in_scene`.
pub async fn controlled_tokens_in_scene(
    conn: &mut PgConnection,
    user_id: Uuid,
    scene_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let granted_actors: Vec<Uuid> = sqlx::query!(
        "SELECT actor_id, level FROM world_actor_permissions WHERE user_id = $1",
        user_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter(|row| is_owner_level(&row.level))
    .map(|row| row.actor_id)
    .collect();
    sqlx::query_scalar!(
        "SELECT token_id FROM tokens
         WHERE scene_id = $1 AND (owner_user_id = $2 OR actor_id = ANY($3))",
        scene_id,
        user_id,
        &granted_actors,
    )
    .fetch_all(&mut *conn)
    .await
}

// ---------------------------------------------------------------------------
// auth::level_visibility
// ---------------------------------------------------------------------------

/// `auth::level_visibility::levels_of_scene`.
pub async fn levels_of_scene(
    conn: &mut PgConnection,
    scene_id: Uuid,
) -> Result<Vec<LevelBrief>, sqlx::Error> {
    sqlx::query_as!(
        LevelBrief,
        "SELECT level_id, sort_order, is_entry FROM scene_levels
         WHERE scene_id = $1 ORDER BY sort_order ASC",
        scene_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// `auth::level_visibility::levels_stood_on`.
pub async fn levels_stood_on(
    conn: &mut PgConnection,
    user_id: Uuid,
    scene_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let controlled = controlled_tokens_in_scene(conn, user_id, scene_id).await?;
    if controlled.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar!(
        "SELECT DISTINCT level_id FROM tokens WHERE token_id = ANY($1)",
        &controlled
    )
    .fetch_all(&mut *conn)
    .await
}

/// `auth::level_visibility::readable_levels`.
pub async fn readable_levels(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_gm: bool,
    scene_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let levels = levels_of_scene(conn, scene_id).await?;
    let standing_on = if is_gm {
        Vec::new()
    } else {
        levels_stood_on(conn, user_id, scene_id).await?
    };
    Ok(readable(&levels, is_gm, &standing_on))
}

/// `auth::level_visibility::level_for_read`.
pub async fn level_for_read(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_gm: bool,
    scene_id: Uuid,
    requested: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let levels = levels_of_scene(conn, scene_id).await?;
    let standing_on = if is_gm {
        Vec::new()
    } else {
        levels_stood_on(conn, user_id, scene_id).await?
    };
    Ok(resolve(&levels, is_gm, &standing_on, requested))
}

/// `auth::level_visibility::level_for_viewer`.
pub async fn level_for_viewer(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
    requested: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let is_gm = is_dm_of_scene(conn, user_id, is_admin, scene_id).await?;
    level_for_read(conn, user_id, is_gm, scene_id, requested).await
}

/// `auth::level_visibility::entry_level`.
pub async fn entry_level(conn: &mut PgConnection, scene_id: Uuid) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT level_id FROM scene_levels WHERE scene_id = $1 AND is_entry = true LIMIT 1",
        scene_id
    )
    .fetch_one(&mut *conn)
    .await
}
